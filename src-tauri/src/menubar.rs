//! 메뉴 바 트레이 제목·팝오버 상태를 최신으로 유지하는 백그라운드 갱신기.
//!
//! 조회(5분마다, 시작 시 즉시 한 번 포함)와 틱(30초마다) 루프를 각각
//! `tauri::async_runtime::spawn`으로 띄운다. 조회 루프는 그룹웨어에서 이번 달 출결과 오늘 출근
//! 기록을 받아 `Mutex<Snapshot>`에 저장한다 — 지난달 행은 이미 끝난 달이라 달이 바뀔 때만 다시
//! 받는다. 틱 루프는 스냅숏 + "지금"으로 `attendance::menubar::build_state`를 호출해 트레이
//! 제목·팝오버(`menubar://state`)를 갱신하고, `attendance::menubar::due_notifications`로 지금
//! 보낼 알림을 고른다. 계산 자체(출퇴근·월 과부족)는 `attendance::menubar`의 순수 함수가 맡고,
//! 이 모듈은 I/O(조회·알림·설정 저장)와 "지금"을 더하는 일만 한다.

use crate::{
    analyze_groupware_data,
    attendance::{
        menubar::{build_state, due_notifications, MenuBarState, NotifyKind},
        model::{Analysis, ItemRule, RawRow},
        rules::load_rules,
        time::parse_hm,
    },
    groupware::{self, GroupwareError},
    prefs::{load_prefs, save_prefs, SentNotification},
    rules_path,
};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

/// 트레이 아이콘 id. 배경 루프가 `app.tray_by_id`로 제목을 갱신할 때도 같은 값을 쓴다.
pub const TRAY_ID: &str = "menubar-tray";
/// 팝오버·`menubar_state` 명령이 받는 이벤트 이름. 페이로드는 `MenuBarSnapshot`.
const STATE_EVENT: &str = "menubar://state";
/// 로그인 필요 상태일 때 트레이 제목에 쓰는 문구. `attendance::menubar::build_state`는 로그인
/// 여부를 모르므로(순수 함수), 이 갱신기가 `state.title` 대신 덮어쓴다.
const LOGIN_REQUIRED_TITLE: &str = "로그인 필요";

const FETCH_INTERVAL: Duration = Duration::from_secs(5 * 60);
const TICK_INTERVAL: Duration = Duration::from_secs(30);
/// 잔여 연차는 하루에 몇 번 바뀌지 않으므로 이 간격보다 자주 받지 않는다(수동 새로고침은 예외).
const ANNUAL_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// 백그라운드 조회가 채우는 값. 계산(`build_state`)은 틱마다 "지금"과 함께 다시 하므로, 여기엔
/// 그 계산의 입력만 둔다.
#[derive(Default)]
struct Snapshot {
    rows_this: Vec<RawRow>,
    rows_prev: Vec<RawRow>,
    /// `rows_prev`를 받아 둔 "이번 달"(1일). 이 값이 지금의 이번 달과 달라야(달이 바뀌어야)
    /// 지난달 행을 다시 받는다 — 지난달은 이미 끝난 달이라 자주 바뀔 이유가 없다.
    prev_cached_for: Option<NaiveDate>,
    custom: BTreeMap<String, ItemRule>,
    arrival: Option<i32>,
    bonus: bool,
    /// 이번 휴가 연도의 잔여 연차(일). 조회에 실패했거나 아직 받지 못했으면 None.
    annual_remaining: Option<f64>,
    /// 잔여 연차를 마지막으로 받는 데 성공한 시각. 1시간 간격 판단에 쓴다.
    annual_fetched_at: Option<DateTime<Local>>,
    last_fetched_at: Option<DateTime<Local>>,
    login_required: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct SnapshotState(Mutex<Snapshot>);

/// 잠금이 오염됐더라도(이전 보유자가 패닉) 안의 값을 그대로 꺼내 쓴다 — 배경 루프가 한 번의
/// 패닉으로 영영 멈추지 않도록 한다. 임계 구역 안에서 패닉하지 않는 한 값 자체는 항상 멀쩡하다.
fn with_snapshot<T>(app: &AppHandle, f: impl FnOnce(&mut Snapshot) -> T) -> T {
    let state = app.state::<SnapshotState>();
    let mut guard = state.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&mut guard)
}

fn read_snapshot<T>(app: &AppHandle, f: impl FnOnce(&Snapshot) -> T) -> T {
    let state = app.state::<SnapshotState>();
    let guard = state.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    f(&guard)
}

/// 팝오버·`menubar_state`/`menubar_refresh` 명령이 주고받는 값.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MenuBarSnapshot {
    /// 트레이 제목과 같은 문구. 로그인이 필요하면 `state.title` 대신 이 값을 쓴다.
    pub title: String,
    pub state: MenuBarState,
    /// 마지막으로 조회에 성공한 시각(RFC3339). 아직 한 번도 성공하지 못했으면 `null`.
    pub last_fetched_at: Option<String>,
    pub login_required: bool,
    pub error: Option<String>,
    /// 잔여 연차(일). 조회에 실패했거나 아직 받지 못했으면 `null`.
    pub annual_remaining: Option<f64>,
}

fn snapshot_payload(snapshot: &Snapshot) -> MenuBarSnapshot {
    let now = Local::now();
    let today = now.date_naive();
    let now_min = now.hour() as i32 * 60 + now.minute() as i32;
    let state = build_state(
        &snapshot.rows_this,
        &snapshot.rows_prev,
        &snapshot.custom,
        today,
        now_min,
        snapshot.arrival,
        snapshot.bonus,
    );
    let title = if snapshot.login_required {
        LOGIN_REQUIRED_TITLE.to_owned()
    } else {
        state.title.clone()
    };
    MenuBarSnapshot {
        title,
        state,
        last_fetched_at: snapshot.last_fetched_at.map(|time| time.to_rfc3339()),
        login_required: snapshot.login_required,
        error: snapshot.error.clone(),
        annual_remaining: snapshot.annual_remaining,
    }
}

/// `report.in_progress_arrival`(그룹웨어 출결 상세)을 우선 쓰고, 없으면 메인 화면 기준 오늘
/// 출근 기록(`fallback_arrival`)으로 대신한다 — `lib.rs`의 `analyze_groupware_data`와 같은
/// 대체 규칙이다. 그 경우 오늘 항목을 알 수 없으므로 보너스(4시간 가산) 여부는 `false`로 둔다.
fn today_arrival_and_bonus(analysis: &Analysis, fallback_arrival: Option<i32>) -> (Option<i32>, bool) {
    match analysis {
        Analysis::Ready { report } => (
            report.in_progress_arrival.as_deref().and_then(parse_hm).or(fallback_arrival),
            report.in_progress_bonus,
        ),
        Analysis::NeedsRules { .. } => (fallback_arrival, false),
    }
}

/// 이번 달 출결 + 오늘 출근 기록을 받아 스냅숏을 갱신한다. 달이 바뀌었으면 지난달 행도 받는다.
/// 로그인이 필요하거나 조회에 실패해도 기존 스냅숏(마지막으로 성공한 값)은 그대로 두고
/// `login_required`/`error`만 갱신한다 — 트레이 제목이 갑자기 비지 않도록 하기 위해서다.
async fn fetch_once(app: &AppHandle, manual: bool) {
    let today = Local::now().date_naive();
    let this_month = today.with_day(1).expect("1일은 항상 있다");
    let custom = match rules_path(app) {
        Ok(path) => load_rules(&path),
        Err(message) => {
            with_snapshot(app, |snapshot| snapshot.error = Some(message));
            return;
        }
    };

    match groupware::fetch(app, this_month).await {
        Ok(data) => {
            let analysis = analyze_groupware_data(app, this_month, &data);
            let (arrival, bonus) = match &analysis {
                Ok(value) => today_arrival_and_bonus(value, data.today_arrival),
                Err(_) => (data.today_arrival, false),
            };
            let need_prev = with_snapshot(app, move |snapshot| {
                let need_prev = snapshot.prev_cached_for != Some(this_month);
                snapshot.rows_this = data.rows;
                snapshot.custom = custom;
                snapshot.arrival = arrival;
                snapshot.bonus = bonus;
                snapshot.last_fetched_at = Some(Local::now());
                snapshot.login_required = false;
                snapshot.error = None;
                need_prev
            });
            if need_prev {
                fetch_prev_month(app, this_month).await;
            }
            fetch_annual_remaining(app, today, manual).await;
        }
        Err(GroupwareError::LoginRequired { .. }) => {
            with_snapshot(app, |snapshot| snapshot.login_required = true);
        }
        Err(GroupwareError::Failed { message }) => {
            with_snapshot(app, |snapshot| {
                snapshot.login_required = false;
                snapshot.error = Some(message);
            });
        }
    }
}

/// 잔여 연차를 받아 스냅숏에 둔다. 마지막 성공 뒤 1시간이 안 지났으면(수동 새로고침 제외) 건너뛴다.
/// 실패하면 잔여 연차를 None으로 두고 다음 조회 때 다시 시도한다 — 출결 표시에는 영향을 주지 않는다.
async fn fetch_annual_remaining(app: &AppHandle, today: NaiveDate, manual: bool) {
    let fresh = read_snapshot(app, |snapshot| {
        snapshot.annual_remaining.is_some()
            && snapshot.annual_fetched_at.is_some_and(|fetched| {
                Local::now()
                    .signed_duration_since(fetched)
                    .to_std()
                    .is_ok_and(|elapsed| elapsed < ANNUAL_INTERVAL)
            })
    });
    if fresh && !manual {
        return;
    }
    let remaining = groupware::fetch_annual_remaining(app, today).await.ok();
    with_snapshot(app, |snapshot| {
        snapshot.annual_remaining = remaining;
        snapshot.annual_fetched_at = remaining.map(|_| Local::now());
    });
}

/// 지난달(완료된 달) 출결 행을 받아 캐시한다. 실패해도 기존 캐시를 그대로 두고 조용히 넘어간다
/// — 이번 달 조회는 이미 끝났으니 지난달 하나 때문에 전체를 실패로 보이지 않게 한다.
async fn fetch_prev_month(app: &AppHandle, this_month: NaiveDate) {
    let prev_month_ref = this_month.pred_opt().unwrap_or(this_month);
    if let Ok(rows_prev) = groupware::fetch_rows(app, prev_month_ref).await {
        with_snapshot(app, |snapshot| {
            snapshot.rows_prev = rows_prev;
            snapshot.prev_cached_for = Some(this_month);
        });
    }
}

fn notify_kind_text(kind: NotifyKind) -> &'static str {
    match kind {
        NotifyKind::Before => "before",
        NotifyKind::Leave => "leave",
        NotifyKind::Month => "month",
    }
}

fn parse_notify_kind(text: &str) -> Option<NotifyKind> {
    match text {
        "before" => Some(NotifyKind::Before),
        "leave" => Some(NotifyKind::Leave),
        "month" => Some(NotifyKind::Month),
        _ => None,
    }
}

/// `payload.state`와 저장된 설정(`prefs`)을 보고 지금 보낼 알림을 고른 뒤 보내고, 중복 전송을
/// 막기 위해 오늘 보낸 기록을 저장한다. 로그인이 필요한 동안은 스냅숏이 마지막으로 성공한 값
/// 그대로라 지난 시각 기준으로 잘못 울릴 수 있으므로 보내지 않는다.
async fn send_due_notifications(app: &AppHandle, payload: &MenuBarSnapshot) {
    if payload.login_required {
        return;
    }
    let Ok(mut prefs) = load_prefs(app) else {
        return;
    };
    let now = Local::now();
    let today_text = now.date_naive().format("%Y-%m-%d").to_string();
    let now_min = now.hour() as i32 * 60 + now.minute() as i32;
    let already: Vec<NotifyKind> = prefs
        .sent_notifications
        .iter()
        .filter(|sent| sent.date == today_text)
        .filter_map(|sent| parse_notify_kind(&sent.kind))
        .collect();
    let enabled = [prefs.notify_before, prefs.notify_leave, prefs.notify_month];
    let due = due_notifications(&payload.state, now_min, prefs.notify_before_min, enabled, &already);
    if due.is_empty() {
        return;
    }
    // 재시작 뒤에도 중복 전송을 막는 기록은 오늘 것만 남긴다(자정이 지나면 자연히 정리된다).
    prefs.sent_notifications.retain(|sent| sent.date == today_text);
    for (kind, message) in due {
        if let Err(error) = app
            .notification()
            .builder()
            .title("아마란스 근무시간 계산기")
            .body(message)
            .show()
        {
            eprintln!("퇴근 알림을 보낼 수 없습니다: {error}");
        }
        prefs.sent_notifications.push(SentNotification {
            date: today_text.clone(),
            kind: notify_kind_text(kind).to_owned(),
        });
    }
    if let Err(error) = save_prefs(app, &prefs) {
        eprintln!("알림 전송 기록을 저장할 수 없습니다: {error}");
    }
}

/// 스냅숏 + "지금"으로 트레이 제목·팝오버를 갱신하고, 지금 보낼 알림을 보낸다.
async fn tick_once(app: &AppHandle) -> MenuBarSnapshot {
    let payload = read_snapshot(app, snapshot_payload);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_title(Some(&payload.title));
    }
    let _ = app.emit(STATE_EVENT, payload.clone());
    send_due_notifications(app, &payload).await;
    payload
}

/// 첫 실행 때 안내 알림을 한 번 보낸다. 데스크톱 알림 플러그인의 권한 확인·요청은 항상
/// 허용으로 답하는 빈 함수라, macOS 허용 창은 첫 알림을 보낼 때 뜨고 그 알림은 버려진다.
/// 실제 퇴근 알림 대신 이 안내 알림이 버려지도록 앱을 띄우자마자 보낸다.
fn send_notification_intro_once(app: &AppHandle) {
    let Ok(mut prefs) = load_prefs(app) else {
        return;
    };
    if prefs.notification_intro_sent {
        return;
    }
    if let Err(error) = app
        .notification()
        .builder()
        .title("아마란스 근무시간 계산기")
        .body("메뉴 바에서 퇴근 시간을 알려 드릴게요.")
        .show()
    {
        eprintln!("안내 알림을 보낼 수 없습니다: {error}");
        return;
    }
    prefs.notification_intro_sent = true;
    if let Err(error) = save_prefs(app, &prefs) {
        eprintln!("알림 안내 기록을 저장할 수 없습니다: {error}");
    }
}

/// 배경 갱신기를 띄운다. `setup`에서 한 번만 부른다. 앱 상태(`SnapshotState`)를 등록하고,
/// 첫 실행이면 안내 알림으로 macOS 알림 허용 창을 먼저 띄우고, 조회(5분)·틱(30초) 루프를 각각 띄운다.
pub fn spawn(app: AppHandle) {
    app.manage(SnapshotState::default());
    send_notification_intro_once(&app);

    let fetch_app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            fetch_once(&fetch_app, false).await;
            tokio::time::sleep(FETCH_INTERVAL).await;
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            tick_once(&app).await;
            tokio::time::sleep(TICK_INTERVAL).await;
        }
    });
}

/// 팝오버 첫 렌더·창이 다시 포커스를 받을 때 부른다.
#[tauri::command]
pub fn menubar_state(app: AppHandle) -> MenuBarSnapshot {
    read_snapshot(&app, snapshot_payload)
}

/// 팝오버의 ↻ 버튼. 지금 바로 조회하고 트레이·팝오버를 갱신한 뒤 그 결과를 돌려준다.
#[tauri::command]
pub async fn menubar_refresh(app: AppHandle) -> MenuBarSnapshot {
    fetch_once(&app, true).await;
    tick_once(&app).await
}

/// 팝오버의 ↗ 버튼. 메인 창을 보이고 초점을 맞춘다.
#[tauri::command]
pub fn open_main_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "메인 창을 찾을 수 없습니다".to_owned())?;
    window.show().map_err(|error| format!("메인 창을 열 수 없습니다: {error}"))?;
    window
        .set_focus()
        .map_err(|error| format!("메인 창에 초점을 맞출 수 없습니다: {error}"))
}

/// 로그인이 필요한 상태에서 팝오버의 「그룹웨어 로그인」 버튼. 기존 로그인 창 열기 로직을
/// 그대로 재사용한다.
#[tauri::command]
pub fn open_login(app: AppHandle) -> Result<bool, String> {
    groupware::open_login_window(&app).map_err(|error| error.message())
}

/// 팝오버 ⚙ 메뉴·우클릭 메뉴의 「종료」.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}
