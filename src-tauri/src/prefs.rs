//! 알림·자동 업데이트·로그인 시 자동 실행 설정을 저장합니다. `app_config_dir/app-prefs.json`.
//!
//! 저장·불러오기는 `draft.rs`의 `load_settings`/`save_settings` 패턴을 그대로 따릅니다.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tauri::{AppHandle, Manager};

/// 오늘 이미 보낸 알림 한 건입니다. 앱을 재시작해도 같은 알림을 다시 보내지 않도록 기록해 둡니다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SentNotification {
    /// YYYY-MM-DD
    pub date: String,
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppPrefs {
    /// 퇴근 N분 전 알림을 보낼지.
    pub notify_before: bool,
    /// 퇴근 몇 분 전에 알릴지.
    pub notify_before_min: i32,
    /// 퇴근 시각(8시간 채움) 알림을 보낼지.
    pub notify_leave: bool,
    /// 이번 달 부족분을 다 채우는 시각 알림을 보낼지.
    pub notify_month: bool,
    /// 로그인 시 앱을 자동으로 실행할지.
    pub launch_at_login: bool,
    /// 오늘 이미 보낸 알림 기록(날짜·종류). 중복 전송을 막는 데 씁니다.
    pub sent_notifications: Vec<SentNotification>,
    /// 첫 실행 안내 알림을 보냈는지. macOS 는 첫 알림을 보낼 때 허용 창을 띄우고 그 알림은
    /// 버리므로, 안내 알림으로 허용 창을 미리 띄워 실제 퇴근 알림을 잃지 않게 합니다.
    pub notification_intro_sent: bool,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            notify_before: true,
            notify_before_min: 10,
            notify_leave: true,
            notify_month: true,
            launch_at_login: false,
            sent_notifications: Vec::new(),
            notification_intro_sent: false,
        }
    }
}

fn prefs_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("app-prefs.json"))
        .map_err(|error| format!("설정 폴더를 찾을 수 없습니다: {error}"))
}

pub fn load_prefs(app: &AppHandle) -> Result<AppPrefs, String> {
    match fs::read(prefs_path(app)?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppPrefs::default()),
        Err(error) => Err(format!("환경 설정을 읽을 수 없습니다: {error}")),
    }
}

pub fn save_prefs(app: &AppHandle, prefs: &AppPrefs) -> Result<(), String> {
    let path = prefs_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("설정 폴더를 만들 수 없습니다: {error}"))?;
    }
    let json = serde_json::to_vec_pretty(prefs)
        .map_err(|error| format!("환경 설정을 변환할 수 없습니다: {error}"))?;
    fs::write(&path, json).map_err(|error| format!("환경 설정을 저장할 수 없습니다: {error}"))
}

#[tauri::command]
pub fn get_prefs(app: AppHandle) -> Result<AppPrefs, String> {
    load_prefs(&app)
}

/// 환경 설정을 저장하고, 로그인 시 자동 실행 값이 바뀌었으면 OS 등록도 맞춥니다.
#[tauri::command]
pub fn set_prefs(app: AppHandle, prefs: AppPrefs) -> Result<(), String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_autostart::ManagerExt;
        let manager = app.autolaunch();
        let result = if prefs.launch_at_login { manager.enable() } else { manager.disable() };
        if let Err(error) = result {
            eprintln!("로그인 시 자동 실행 설정을 바꿀 수 없습니다: {error}");
        }
    }
    save_prefs(&app, &prefs)
}

#[cfg(test)]
mod tests {
    use super::AppPrefs;

    #[test]
    fn defaults_match_plan() {
        let prefs = AppPrefs::default();
        assert!(prefs.notify_before);
        assert_eq!(prefs.notify_before_min, 10);
        assert!(prefs.notify_leave);
        assert!(prefs.notify_month);
        assert!(!prefs.launch_at_login);
        assert!(prefs.sent_notifications.is_empty());
    }

    #[test]
    fn serializes_as_camel_case() {
        let json = serde_json::to_string(&AppPrefs::default()).unwrap();
        assert!(json.contains("\"notifyBeforeMin\":10"));
        assert!(json.contains("\"launchAtLogin\":false"));
        assert!(json.contains("\"sentNotifications\":[]"));
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let prefs: AppPrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs, AppPrefs::default());
    }
}
