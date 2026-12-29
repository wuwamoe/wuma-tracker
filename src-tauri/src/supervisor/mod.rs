mod handle;
mod tracking;

pub use handle::{SupervisorCommand, SupervisorHandle};
use tracking::Tracking;

use crate::app_state::{self, StateHandle};
use crate::collector::CollectorMessage;
use crate::collector::offsets::TrackerConfig;
use crate::peer_manager::PeerManager;
use crate::protocol::{RtcSignal, SignalPacket};
use crate::signaling::SignalingHandler;
use crate::signaling::room_code::generate_room_code_base36;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

pub struct Supervisor {
    signaling_handler: SignalingHandler,
    peer_manager: PeerManager,
    tracking: Tracking,
    inbound_rx: mpsc::Receiver<SignalPacket>,
    // (url, attempt_count) — 외부 연결 자동 재연결 채널
    reconnect_tx: mpsc::Sender<(String, u32)>,
    reconnect_rx: mpsc::Receiver<(String, u32)>,
}

impl Supervisor {
    pub fn new(offsets: Arc<Mutex<Option<TrackerConfig>>>) -> Self {
        let (inbound_tx, inbound_rx) = mpsc::channel(128);
        let (outbound_tx, outbound_rx) = mpsc::channel(128);
        let (reconnect_tx, reconnect_rx) = mpsc::channel(4);

        let signaling_handler = SignalingHandler::new(inbound_tx, outbound_rx);
        let peer_manager = PeerManager::new(outbound_tx);

        Self {
            signaling_handler,
            peer_manager,
            tracking: Tracking::new(offsets),
            inbound_rx,
            reconnect_tx,
            reconnect_rx,
        }
    }

    pub async fn run(
        &mut self,
        app_handle: AppHandle,
        ip: String,
        port: u16,
        mut command_rx: mpsc::Receiver<SupervisorCommand>,
        shutdown_token: CancellationToken,
    ) -> Result<(), String> {
        log::info!("Starting RtcSupervisor...");

        if let Err(e) = self
            .signaling_handler
            .restart_local_server(StateHandle::from_app(&app_handle), ip, port)
            .await
        {
            log::error!("Failed to start SignalingHandler: {}", e);
            crate::events::report_error_toast(
                &app_handle,
                format!("서버 시작 실패 (포트 {}): {}", port, e),
            );
        } else {
            log::info!("SignalingHandler started.");
        }

        log::info!("RtcSupervisor is now running. Waiting for events...");
        loop {
            tokio::select! {
                _ = shutdown_token.cancelled() => {
                    log::info!("Shutdown signal received. Shutting down RtcSupervisor.");
                    break;
                }

                Some(event) = self.inbound_rx.recv() => {
                    log::debug!("Supervisor received event: {:?}", event);
                    let client_id = event.from.clone();
                    let result = match event.msg {
                        RtcSignal::NewPeer => {
                            self.peer_manager.handle_new_external_client(client_id).await
                        }
                        RtcSignal::PeerLeft => {
                            self.peer_manager.handle_client_disconnect(client_id).await
                        }
                        RtcSignal::NewLocalPeer => {
                            self.peer_manager.handle_new_local_client(client_id).await
                        }
                        _ => self.peer_manager.handle_signaling_message(event).await,
                    };

                    if let Err(e) = result {
                        log::error!("Error handling event: {}", e);
                    }
                }

                Some(msg) = self.tracking.recv() => {
                    match msg {
                        CollectorMessage::Data(player_info) => {
                            if let Err(e) = app_handle.emit(crate::events::EVENT_LOCATION_CHANGE, player_info.clone()) {
                                log::error!("Error sending location to frontend: {}", e);
                            }
                            if let Err(e) = self.peer_manager.broadcast_data(&player_info).await {
                                log::error!("Error broadcasting data: {}", e);
                            }
                        }
                        CollectorMessage::Terminated => {
                            log::error!("Process terminated. Detaching...");
                            self.tracking.detach().await;
                            app_state::mutate_global_state(&app_handle, |s| s.proc_state = app_state::PROC_DETACHED);
                            // "게임 종료 시 트래커도 종료": 트레이 메뉴 "종료"와 같은 경로로
                            // 나가므로 run_return 이후의 드라이버 정지/정리도 그대로 탄다.
                            let exit_with_game = crate::config::load(app_handle.clone())
                                .await
                                .ok()
                                .and_then(|c| c.exit_with_game)
                                .unwrap_or(false);
                            if exit_with_game {
                                log::info!("Game exited; exiting tracker (exitWithGame).");
                                app_handle.exit(0);
                            }
                        }
                        CollectorMessage::TransientError(e) => {
                            if let Err(e) = app_handle.emit(crate::events::EVENT_TRACKER_ERROR, e.clone()) {
                                log::error!("Error sending collector error to frontend: {}", e);
                            }
                        }
                        CollectorMessage::CheckNearest => self.peer_manager.send_hotkey(RtcSignal::CheckNearest).await,
                        CollectorMessage::ViewNearest => self.peer_manager.send_hotkey(RtcSignal::ViewNearest).await,
                        CollectorMessage::BackendLabel(name) => {
                            log::info!("Successfully found and locked onto offset: {}", name);
                            app_state::mutate_global_state(&app_handle, |s| s.active_offset_name = Some(name.clone()));
                        }
                    }
                }

                Some((url, attempt)) = self.reconnect_rx.recv() => {
                    log::info!("[External] 자동 재연결 시도 {}/{}", attempt, crate::signaling::MAX_RECONNECT_ATTEMPTS);
                    let code = crate::signaling::room_code_from_url(&url);
                    match self.signaling_handler.connect_to_external_server(
                        StateHandle::from_app(&app_handle),
                        url,
                        0, // 성공 시 attempt 리셋 → 다음 끊김 시 처음부터
                        self.reconnect_tx.clone(),
                    ).await {
                        Ok(_) => {
                            app_state::mutate_global_state(&app_handle, |s| s.external_connection_code = Some(code));
                            log::info!("[External] 자동 재연결 성공");
                        }
                        Err(e) => {
                            log::error!("[External] 자동 재연결 실패 ({}회 시도 후 포기): {}", attempt, e);
                        }
                    }
                }

                Some(command) = command_rx.recv() => {
                    match command {
                        SupervisorCommand::AttachProcess(proc_name, responder) => {
                            let result = self.tracking.attach(app_handle.clone(), &proc_name).await;
                            let _ = responder.send(result);
                        }
                        SupervisorCommand::LaunchAndAttach(path, args, responder) => {
                            let result = self.tracking.launch_and_attach(app_handle.clone(), &path, args.as_deref()).await;
                            let _ = responder.send(result);
                        }
                        SupervisorCommand::RestartSignalingServer => {
                            let config = crate::config::load_or_default(app_handle.clone()).await;
                            self.tracking.apply_config(&app_handle, &config);
                            let (listen_ip, listen_port) = crate::config::listen_addr(&config);
                            if let Err(e) = self.signaling_handler.restart_local_server(
                                StateHandle::from_app(&app_handle),
                                listen_ip,
                                listen_port,
                            ).await {
                                log::error!("Restart local signaling server failed: {}", e);
                                // QUIRK(WUMA-67): shows run()'s startup port, not listen_port.
                                crate::events::report_error_toast(&app_handle, format!("서버 시작 실패 (포트 {}): {}", port, e));
                            }
                        }
                        SupervisorCommand::RestartExternalConnection(responder) => {
                            let code = generate_room_code_base36();
                            let url = crate::signaling::concourse_url(&code);
                            match self.signaling_handler.connect_to_external_server(
                                StateHandle::from_app(&app_handle),
                                url,
                                0,
                                self.reconnect_tx.clone(),
                            ).await {
                                Ok(_) => {
                                    let code_clone = code.clone();
                                    app_state::mutate_global_state(&app_handle, |s| s.external_connection_code = Some(code_clone));
                                    let _ = responder.send(Ok(code));
                                }
                                Err(e) => {
                                    log::error!("Restart external signaling server failed: {}", e);
                                    app_state::mutate_global_state(&app_handle, |s| s.external_connection_code = None);
                                    let _ = responder.send(Err(e));
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }
}
