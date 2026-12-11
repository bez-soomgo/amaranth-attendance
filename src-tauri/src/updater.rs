//! 자동 업데이트. 시작 30초 뒤와 이후 6시간마다 새 릴리스를 확인하고, 있으면 알림을 보내고
//! `updater://available` 이벤트로 팝오버에 알립니다. 설치는 `install_update` 명령으로 받아 설치한 뒤
//! 앱을 재시작합니다. 확인 중 오류는 앱을 중단시키지 않고 표준 오류로만 남깁니다.

use serde::{Deserialize, Serialize};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

/// 새 버전을 찾았을 때 emit 하는 이벤트 이름입니다. payload 는 `UpdateInfo`.
const EVENT_AVAILABLE: &str = "updater://available";
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(30);
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// 팝오버·알림에 보여 줄 업데이트 정보입니다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

impl From<&Update> for UpdateInfo {
    fn from(update: &Update) -> Self {
        Self { version: update.version.clone(), notes: update.body.clone() }
    }
}

/// 확인은 됐지만 아직 설치하지 않은 업데이트입니다. `install_update` 가 여기서 꺼내 씁니다.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Update>>);

/// 이번 실행에서 이미 알림을 보낸 버전입니다. 같은 버전으로 중복 알림을 보내지 않습니다.
#[derive(Default)]
struct NotifiedVersion(Mutex<Option<String>>);

fn pending_slot(app: &AppHandle) -> Option<tauri::State<'_, PendingUpdate>> {
    app.try_state::<PendingUpdate>()
}

/// 새 버전을 한 번 확인합니다. 찾으면 상태에 보관하고 `UpdateInfo` 를 돌려줍니다. 오류는 로그만 남기고
/// `None` 을 돌려줍니다(앱을 중단시키지 않습니다).
async fn check_now(app: &AppHandle) -> Option<UpdateInfo> {
    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(error) => {
            eprintln!("업데이터를 준비할 수 없습니다: {error}");
            return None;
        }
    };
    let update = match updater.check().await {
        Ok(update) => update,
        Err(error) => {
            eprintln!("업데이트 확인에 실패했습니다: {error}");
            return None;
        }
    };
    let info = update.as_ref().map(UpdateInfo::from);
    if let Some(slot) = pending_slot(app) {
        if let Ok(mut pending) = slot.0.lock() {
            *pending = update;
        }
    }
    info
}

/// 사용자가 직접 누를 때(팝오버의 「업데이트 확인」)의 확인 명령입니다.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Option<UpdateInfo> {
    check_now(&app).await
}

/// 확인해 둔 업데이트를 받아 설치한 뒤 앱을 재시작합니다. 먼저 확인된 업데이트가 없으면 오류를 돌려줍니다.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let update = {
        let slot = pending_slot(&app).ok_or_else(|| "업데이트 확인을 먼저 하세요".to_owned())?;
        let mut pending = slot
            .0
            .lock()
            .map_err(|_| "업데이트 상태를 읽을 수 없습니다".to_owned())?;
        pending.take()
    };
    let Some(update) = update else {
        return Err("설치할 업데이트가 없습니다. 먼저 확인하세요".to_owned());
    };
    update
        .download_and_install(|_chunk_length, _content_length| {}, || {})
        .await
        .map_err(|error| format!("업데이트 설치에 실패했습니다: {error}"))?;
    app.restart();
}

/// 새 버전을 찾으면(이번 실행에서 처음이면) 알림을 보내고 이벤트를 emit합니다.
fn announce(app: &AppHandle, info: &UpdateInfo) {
    let notified = app.try_state::<NotifiedVersion>();
    if let Some(notified) = &notified {
        if let Ok(mut last) = notified.0.lock() {
            if last.as_deref() == Some(info.version.as_str()) {
                return;
            }
            *last = Some(info.version.clone());
        }
    }
    let _ = app.emit(EVENT_AVAILABLE, info.clone());
    if let Err(error) = app
        .notification()
        .builder()
        .title("아마란스 근무시간 계산기")
        .body(format!("새 버전 v{} 이 있습니다", info.version))
        .show()
    {
        eprintln!("업데이트 알림을 보낼 수 없습니다: {error}");
    }
}

/// 시작 30초 뒤 한 번, 이후 6시간마다 새 릴리스를 확인하는 백그라운드 작업을 띄웁니다. `setup` 에서
/// 한 번만 부릅니다.
pub fn spawn_update_checker(app: AppHandle) {
    if pending_slot(&app).is_none() {
        app.manage(PendingUpdate::default());
    }
    if app.try_state::<NotifiedVersion>().is_none() {
        app.manage(NotifiedVersion::default());
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            if let Some(info) = check_now(&app).await {
                announce(&app, &info);
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::UpdateInfo;

    #[test]
    fn serializes_as_camel_case() {
        let info = UpdateInfo { version: "0.2.0".to_owned(), notes: Some("메모".to_owned()) };
        let json = serde_json::to_string(&info).unwrap();
        assert_eq!(json, r#"{"version":"0.2.0","notes":"메모"}"#);
    }

    #[test]
    fn notes_absent_serializes_to_null() {
        let info = UpdateInfo { version: "0.2.0".to_owned(), notes: None };
        let json = serde_json::to_string(&info).unwrap();
        assert_eq!(json, r#"{"version":"0.2.0","notes":null}"#);
    }
}
