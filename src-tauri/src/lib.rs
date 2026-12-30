mod app_state;
mod collector;
mod commands;
mod config;
#[cfg(test)]
mod contract_tests;
mod events;
mod game_launcher;
mod logging;
mod metrics;
mod peer_manager;
mod platform;
mod protocol;
mod signaling;
mod supervisor;
mod tray;

use std::sync::Arc;

use crate::supervisor::{Supervisor, SupervisorHandle};
use app_state::{GlobalState, TauriState};
use tokio::sync::{Mutex, mpsc, watch};
use tokio_util::sync::CancellationToken;

/// Setup tasks below run on this tokio runtime; Tauri runs async commands on
/// its own. The two meet only through channels (supervisor_tx, the state
/// watch channel).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[tokio::main]
pub async fn run() {
    logging::init_logger();

    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("install rustls crypto provider");

    let offsets_shared = Arc::new(Mutex::new(None));
    let offsets_for_setup = offsets_shared.clone();
    let offsets_for_supervisor = offsets_shared.clone();

    let mut builder = tauri::Builder::default().plugin(tauri_plugin_clipboard_manager::init());
    builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(desktop)]
    {
        // A second launch brings back the window, even one hidden in the tray.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app);
        }));
    }

    let mut supervisor = Supervisor::new(offsets_for_supervisor);
    let shutdown_token = CancellationToken::new();
    let supervisor_token = shutdown_token.clone();
    let (supervisor_tx, supervisor_rx) = mpsc::channel(32);
    let (global_state_tx, _) = watch::channel(GlobalState::default());

    let app = builder
        .manage(TauriState {
            supervisor: SupervisorHandle::new(supervisor_tx),
            global_state: global_state_tx,
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // 재부팅 후엔 드라이버 서비스(start= demand)를 아무도 다시 시작해주지
            // 않으므로, 앱 실행 시점에 직접 보장한다 (driver_service.rs 참고).
            #[cfg(windows)]
            platform::windows::driver_service::ensure_running();

            // GlobalState 변경을 감지해 프론트엔드로 emit하는 백그라운드 태스크
            app_state::spawn_state_emitter(app.handle());

            // One `metrics ...` log line every 60 s (WUMA-143).
            metrics::spawn_reporter();

            let handle = app.handle().clone();
            tokio::spawn(async move {
                collector::offset_loader::start_offset_loading(handle, offsets_for_setup).await;
            });

            tray::build_tray(app)?;

            tray::install_close_to_tray(app);

            let handle = app.handle().clone();
            tokio::spawn(async move {
                let config = config::load_or_default(handle.clone()).await;
                let (listen_ip, listen_port) = config::listen_addr(&config);

                #[cfg(target_os = "macos")]
                platform::macos::hotkey::apply_config(&handle, &config);

                let start_in_tray = config.start_in_tray.unwrap_or(false);
                tray::show_or_notify_on_start(&handle, start_in_tray);

                supervisor
                    .run(
                        handle,
                        listen_ip,
                        listen_port,
                        supervisor_rx,
                        supervisor_token,
                    )
                    .await
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::find_and_attach,
            commands::write_config,
            commands::restart_server,
            commands::restart_external_signaling_client,
            commands::channel_get_config,
            commands::channel_get_global_state,
            commands::channel_set_global_state,
            commands::is_store_build,
            commands::scan_game_candidates,
            commands::launch_and_attach,
            commands::run_driver_doctor,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run_return(|_app_handle, _event| {});

    // 트레이로 숨겨질 때(WindowEvent::CloseRequested)는 여기 안 오고 계속
    // 트래킹함 — run_return이 실제로 반환하는 건 앱이 진짜로 종료될 때뿐이므로
    // (트레이 메뉴 "종료" -> app.exit(0)), 드라이버 서비스 정지도 여기서만 한다.
    #[cfg(windows)]
    platform::windows::driver_service::stop();
    #[cfg(target_os = "macos")]
    platform::macos::hotkey::shutdown();

    // QUIRK(WUMA-70): the driver is stopped above before the collector is
    // cancelled here.
    println!("Tauri app window closed. Starting final cleanup...");
    shutdown_token.cancel();
    println!("Cleanup complete. Exiting process.");
}
