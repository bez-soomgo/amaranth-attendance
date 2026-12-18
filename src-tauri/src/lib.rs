pub mod attendance;
mod draft;
mod groupware;
mod menubar;
mod prefs;
mod updater;

use attendance::{
    calc::analyze,
    export::write_report,
    groupware::parse_month,
    leave::LeaveStatus,
    model::{Analysis, ItemRule, RawRow, Summary, TodayPlan},
    rules::{load_rules, norm, save_rules},
    time::{fmt_clock, parse_hm},
    today::plan_today as calculate_today_plan,
};
use chrono::{Datelike, Local, NaiveDate};
use groupware::{GroupwareData, GroupwareError};
use std::{collections::BTreeMap, path::PathBuf};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};

/// 조회할 달(`YYYY-MM`)을 그 달 1일로 바꿉니다. 생략하면 이번 달, 형식이 잘못됐거나 이번 달보다
/// 뒤면 오류입니다.
fn resolve_month(month: Option<String>) -> Result<NaiveDate, String> {
    let current = Local::now().date_naive().with_day(1).expect("day 1 exists");
    let month = match month {
        None => current,
        Some(text) => parse_month(&text)
            .ok_or_else(|| "조회할 달 형식이 올바르지 않습니다 (YYYY-MM)".to_owned())?,
    };
    if month > current {
        return Err("이번 달 이후는 조회할 수 없습니다".to_owned());
    }
    Ok(month)
}

/// `menubar` 백그라운드 갱신기도 같은 경로로 사용자 지정 규칙을 읽습니다.
pub(crate) fn rules_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("item-rules.json"))
        .map_err(|error| format!("설정 폴더를 찾을 수 없습니다: {error}"))
}

fn analyze_rows(app: &AppHandle, rows: &[RawRow]) -> Result<Analysis, String> {
    let custom_rules = load_rules(&rules_path(app)?);
    Ok(analyze(rows, &custom_rules, Local::now().date_naive()))
}

/// 그룹웨어에서 받은 원시 데이터를 분석합니다. 출결 상세에는 오늘 행이 없을 수 있어, 메인 화면
/// 기준 오늘 출근 기록(`data.today_arrival`)으로 비어 있는 `in_progress_arrival`을 채웁니다.
/// `fetch_groupware` 명령과 `menubar` 백그라운드 갱신기가 함께 쓰는 공통 경로입니다
/// (조회는 `groupware::fetch`로 하고, 그 결과를 분석하는 이 단계만 공유합니다).
pub(crate) fn analyze_groupware_data(
    app: &AppHandle,
    month: NaiveDate,
    data: &GroupwareData,
) -> Result<Analysis, String> {
    let mut analysis = analyze_rows(app, &data.rows)?;
    if let (Analysis::Ready { report }, Some(arrival)) = (&mut analysis, data.today_arrival) {
        let today = Local::now().date_naive();
        if report.in_progress_arrival.is_none() && !data.rows.iter().any(|row| row.date == today) {
            report.in_progress_arrival = Some(fmt_clock(arrival));
        }
    }
    // 근무일이 없는 달(예: 1일 조회)은 period()가 빈 문자열을 돌려주므로 선택한 달로 채웁니다.
    if let Analysis::Ready { report } = &mut analysis {
        report.period = month.format("%Y-%m").to_string();
    }
    Ok(analysis)
}

fn write_ready_report(analysis: Analysis, out_path: &str) -> Result<(), String> {
    let Analysis::Ready { report } = analysis else {
        return Err("미지정 근태항목이 있어 저장할 수 없습니다".to_owned());
    };
    write_report(&report, PathBuf::from(out_path).as_path())
}

#[tauri::command]
fn set_item_rules(app: AppHandle, rules: BTreeMap<String, ItemRule>) -> Result<(), String> {
    let path = rules_path(&app)?;
    let mut stored = load_rules(&path);
    for (item, rule) in rules {
        stored.insert(norm(&item), rule);
    }
    save_rules(&path, &stored)
}

#[tauri::command]
fn list_item_rules(app: AppHandle) -> Result<BTreeMap<String, ItemRule>, String> {
    Ok(load_rules(&rules_path(&app)?))
}

#[tauri::command]
fn delete_item_rule(app: AppHandle, item: String) -> Result<(), String> {
    let path = rules_path(&app)?;
    let mut stored = load_rules(&path);
    stored.remove(&norm(&item));
    save_rules(&path, &stored)
}

#[tauri::command]
async fn fetch_groupware(app: AppHandle, month: Option<String>) -> Result<Analysis, GroupwareError> {
    let month = resolve_month(month).map_err(|message| GroupwareError::Failed { message })?;
    let data = groupware::fetch(&app, month).await?;
    analyze_groupware_data(&app, month, &data).map_err(|message| GroupwareError::Failed { message })
}

/// 휴가 현황을 조회합니다. `base_date`(YYYY-MM-DD)가 속한 휴가 연도이며, 생략하면 오늘입니다.
#[tauri::command]
async fn fetch_leave_status(
    app: AppHandle,
    base_date: Option<String>,
) -> Result<LeaveStatus, GroupwareError> {
    let base = match base_date {
        None => Local::now().date_naive(),
        Some(text) => NaiveDate::parse_from_str(&text, "%Y-%m-%d").map_err(|_| GroupwareError::Failed {
            message: "기준일 형식이 올바르지 않습니다 (YYYY-MM-DD)".to_owned(),
        })?,
    };
    groupware::fetch_leave_status(&app, base).await
}

#[tauri::command]
async fn open_groupware_login(app: AppHandle) -> Result<bool, String> {
    groupware::open_login_window(&app).map_err(|error| error.message())
}

#[tauri::command]
fn save_groupware_credentials(app: AppHandle, login_id: String, password: String) -> Result<(), String> {
    groupware::save_credentials(&app, &login_id, &password).map_err(|error| error.message())
}

#[tauri::command]
fn clear_groupware_credentials(app: AppHandle) -> Result<(), String> {
    groupware::clear_credentials(&app).map_err(|error| error.message())
}

#[tauri::command]
fn groupware_credentials(app: AppHandle) -> Result<Option<String>, String> {
    groupware::saved_login_id(&app).map_err(|error| error.message())
}

#[tauri::command]
async fn export_groupware_report(
    app: AppHandle,
    out_path: String,
    month: Option<String>,
) -> Result<(), String> {
    let month = resolve_month(month)?;
    let rows = groupware::fetch_rows(&app, month)
        .await
        .map_err(|error| error.message())?;
    let mut analysis = analyze_rows(&app, &rows)?;
    if let Analysis::Ready { report } = &mut analysis {
        report.period = month.format("%Y-%m").to_string();
    }
    write_ready_report(analysis, &out_path)
}

#[tauri::command]
fn draft_settings(app: AppHandle) -> Result<draft::DraftSettings, String> {
    draft::load_settings(&app).map_err(|error| error.message())
}

#[tauri::command]
fn set_draft_settings(app: AppHandle, settings: draft::DraftSettings) -> Result<(), String> {
    draft::save_settings(&app, &settings).map_err(|error| error.message())
}

#[tauri::command]
async fn open_leave_draft(app: AppHandle, request: draft::LeaveRequest) -> Result<(), String> {
    draft::open_leave(&app, request).await.map_err(|error| error.message())
}

#[tauri::command]
async fn open_club_draft(app: AppHandle, request: draft::ClubRequest) -> Result<(), String> {
    draft::open_club(&app, request).await.map_err(|error| error.message())
}

#[tauri::command]
async fn open_self_dev_draft(app: AppHandle, request: draft::SelfDevRequest) -> Result<(), String> {
    draft::open_self_dev(&app, request).await.map_err(|error| error.message())
}

#[tauri::command]
fn draft_status() -> draft::DraftStatus {
    draft::status()
}

#[tauri::command]
fn plan_today(summary: Summary, arrival: String, bonus: bool) -> Result<TodayPlan, String> {
    let arrival = parse_hm(&arrival)
        .ok_or_else(|| "출근 시각 형식이 올바르지 않습니다 (HH:MM)".to_owned())?;
    Ok(calculate_today_plan(&summary, arrival, bonus))
}

/// 트레이 왼쪽 클릭: 팝오버가 보이면 숨기고, 숨어 있으면 트레이 아이콘 아래로 옮긴 뒤 보여 줍니다.
/// 포커스를 잃으면 숨기는 처리는 `WindowEvent::Focused(false)`에서 합니다.
fn toggle_popover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("popover") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    {
        use tauri_plugin_positioner::{Position, WindowExt};
        let _ = window.move_window(Position::TrayBottomCenter);
    }
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_positioner::init())
        .on_window_event(|window, event| match (window.label(), event) {
            // 메인 창은 닫아도 끝내지 않고 숨기기만 합니다 — 메뉴 바 앱은 계속 떠 있습니다.
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                let _ = window.hide();
                api.prevent_close();
            }
            // 팝오버는 바깥을 클릭해 포커스를 잃으면 숨깁니다(네이티브 팝오버처럼 동작).
            ("popover", WindowEvent::Focused(false)) => {
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(|app| {
            #[cfg(desktop)]
            {
                use tauri_plugin_autostart::MacosLauncher;
                app.handle()
                    .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))?;
            }
            // Dock 아이콘 없이 메뉴 바에만 떠 있습니다(메뉴 바 중심 — plan 사용자 결정).
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            updater::spawn_update_checker(app.handle().clone());
            menubar::spawn(app.handle().clone());

            let open_item = MenuItem::with_id(app, "open", "열기", true, None::<&str>)?;
            let refresh_item = MenuItem::with_id(app, "refresh", "새로고침", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &refresh_item, &quit_item])?;

            let tray_icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;
            TrayIconBuilder::with_id(menubar::TRAY_ID)
                .icon(tray_icon)
                .icon_as_template(true)
                .title("…")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => {
                        let _ = menubar::open_main_window(app.clone());
                    }
                    "refresh" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            menubar::menubar_refresh(app).await;
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    let app = tray.app_handle();
                    tauri_plugin_positioner::on_tray_event(app, &event);
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_popover(app);
                    }
                })
                .build(app)?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_item_rules,
            list_item_rules,
            delete_item_rule,
            plan_today,
            fetch_groupware,
            fetch_leave_status,
            open_groupware_login,
            export_groupware_report,
            save_groupware_credentials,
            clear_groupware_credentials,
            groupware_credentials,
            draft_settings,
            set_draft_settings,
            open_leave_draft,
            open_club_draft,
            open_self_dev_draft,
            draft_status,
            prefs::get_prefs,
            prefs::set_prefs,
            updater::check_update,
            updater::install_update,
            menubar::menubar_state,
            menubar::menubar_refresh,
            menubar::open_main_window,
            menubar::open_login,
            menubar::quit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
