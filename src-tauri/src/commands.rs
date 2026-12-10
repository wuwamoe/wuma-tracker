//! Every #[tauri::command] the frontend invokes. The handler list in lib.rs
//! registers them in this order.

use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::app_state::{self, GlobalState, TauriState};
use crate::config::{self, LocalStorageConfig};
use crate::game_launcher;
#[cfg(windows)]
use crate::platform;
use crate::rtc_supervisor::SupervisorCommand;

#[tauri::command]
pub fn is_store_build() -> bool {
    false
}

#[tauri::command]
pub async fn find_and_attach(app_handle: AppHandle) -> Result<(), String> {
    let state = app_handle.state::<TauriState>();
    let (resp_tx, resp_rx) = oneshot::channel();
    state
        .supervisor_tx
        .send(SupervisorCommand::AttachProcess(
            game_launcher::GAME_PROCESS_NAME.to_string(),
            resp_tx,
        ))
        .await
        .map_err(|e| format!("앱 내부 오류: {}", e))?;

    match resp_rx.await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("앱 내부 오류: {}", e)),
    }
}

#[tauri::command]
pub async fn write_config(
    app_handle: AppHandle,
    ip: Option<String>,
    port: Option<u16>,
    use_secure_connection: Option<bool>,
    auto_attach_enabled: Option<bool>,
    start_in_tray: Option<bool>,
    game_path: Option<String>,
    launch_args: Option<String>,
    graphics_preset: Option<String>,
    exit_with_game: Option<bool>,
) -> Result<(), String> {
    let Ok(_) = config::save(
        app_handle,
        LocalStorageConfig {
            ip,
            port,
            use_secure_connection,
            auto_attach_enabled,
            start_in_tray,
            game_path,
            launch_args,
            graphics_preset,
            exit_with_game,
        },
    )
    .await
    else {
        return Err(String::from("Error while saving config"));
    };
    Ok(())
}

/// 드라이버 진단 (specs/0014). Windows 전용.
#[cfg(windows)]
#[tauri::command]
pub async fn run_driver_doctor(
    app_handle: AppHandle,
) -> Result<platform::windows::doctor::DoctorReport, String> {
    let version = app_handle.package_info().version.to_string();
    tokio::task::spawn_blocking(move || platform::windows::doctor::run(&version))
        .await
        .map_err(|e| format!("앱 내부 오류: {}", e))
}

#[cfg(not(windows))]
#[tauri::command]
pub async fn run_driver_doctor() -> Result<(), String> {
    Err("드라이버 진단은 Windows에서만 지원합니다.".to_string())
}

#[tauri::command]
pub async fn scan_game_candidates() -> Vec<String> {
    tokio::task::spawn_blocking(game_launcher::scan_game_candidates)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn launch_and_attach(app_handle: AppHandle, path: String) -> Result<(), String> {
    // 저장된 설정에서 그래픽 프리셋과 커스텀 실행 인자를 읽어 실행에 사용한다.
    // 프리셋은 `-krqlv=<preset>`으로 앞에 붙이고, 둘 다 없으면 인자 없이 실행.
    let mut launch_args = None;
    // QUIRK(WUMA-68): with no config.json, launch args and the gamePath write are skipped.
    if let Ok(config) = config::load(app_handle.clone()).await {
        launch_args = game_launcher::build_launch_args(
            config.graphics_preset.as_deref(),
            config.launch_args.as_deref(),
        );
        let _ = config::save(
            app_handle.clone(),
            LocalStorageConfig {
                game_path: Some(path.clone()),
                ..config
            },
        )
        .await;
    }

    let state = app_handle.state::<TauriState>();
    let (resp_tx, resp_rx) = oneshot::channel();
    state
        .supervisor_tx
        .send(SupervisorCommand::LaunchAndAttach(
            path,
            launch_args,
            resp_tx,
        ))
        .await
        .map_err(|e| format!("앱 내부 오류: {}", e))?;

    match resp_rx.await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("앱 내부 오류: {}", e)),
    }
}

#[tauri::command]
pub async fn restart_server(app_handle: AppHandle) -> Result<(), String> {
    app_handle
        .state::<TauriState>()
        .supervisor_tx
        .send(SupervisorCommand::RestartSignalingServer)
        .await
        .map_err(|e| format!("재시작 실패: {}", e))
}

#[tauri::command]
pub async fn restart_external_signaling_client(app_handle: AppHandle) -> Result<String, String> {
    let (resp_tx, resp_rx) = oneshot::channel();
    app_handle
        .state::<TauriState>()
        .supervisor_tx
        .send(SupervisorCommand::RestartExternalConnection(resp_tx))
        .await
        .map_err(|e| format!("앱 내부 오류: {}", e))?;

    match resp_rx.await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("앱 내부 오류: {}", e)),
    }
}

#[tauri::command]
pub async fn channel_get_config(app_handle: AppHandle) -> Result<LocalStorageConfig, String> {
    // QUIRK(WUMA-68): a missing config.json is an error the frontend shows as a toast.
    config::load(app_handle).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn channel_get_global_state(app_handle: AppHandle) -> GlobalState {
    app_state::get_global_state(&app_handle)
}

#[tauri::command]
pub fn channel_set_global_state(app_handle: AppHandle, value: GlobalState) {
    app_state::set_global_state(&app_handle, value);
}
