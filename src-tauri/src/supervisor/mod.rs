use crate::app_state::{self, StateHandle};
use crate::collector::CollectorMessage;
use crate::collector::offsets::TrackerConfig;
use crate::collector::{NativeCollector, collection_loop};
use crate::peer_manager::PeerManager;
use crate::protocol::{RtcSignal, SignalPacket};
use crate::signaling::SignalingHandler;
use crate::signaling::room_code::generate_room_code_base36;
use anyhow::Result;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub enum SupervisorCommand {
    AttachProcess(String, oneshot::Sender<Result<(), String>>),
    LaunchAndAttach(String, Option<String>, oneshot::Sender<Result<(), String>>),
    RestartSignalingServer,
    RestartExternalConnection(oneshot::Sender<Result<String, String>>),
}

/// What the Tauri commands use to talk to the supervisor loop.
#[derive(Clone)]
pub struct SupervisorHandle {
    tx: mpsc::Sender<SupervisorCommand>,
}

impl SupervisorHandle {
    pub fn new(tx: mpsc::Sender<SupervisorCommand>) -> Self {
        Self { tx }
    }

    /// Sends a command and waits for its reply. Channel failures read
    /// `앱 내부 오류: {e}`, as the commands always reported them.
    async fn ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T, String>>) -> SupervisorCommand,
    ) -> Result<T, String> {
        let (resp_tx, resp_rx) = oneshot::channel();
        self.tx
            .send(make(resp_tx))
            .await
            .map_err(|e| format!("앱 내부 오류: {}", e))?;

        match resp_rx.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(e)) => Err(e),
            Err(e) => Err(format!("앱 내부 오류: {}", e)),
        }
    }

    pub async fn attach(&self, proc_name: String) -> Result<(), String> {
        self.ask(|r| SupervisorCommand::AttachProcess(proc_name, r))
            .await
    }

    pub async fn launch_and_attach(
        &self,
        path: String,
        args: Option<String>,
    ) -> Result<(), String> {
        self.ask(|r| SupervisorCommand::LaunchAndAttach(path, args, r))
            .await
    }

    /// Fire and forget: the result of the restart reaches the user as a toast.
    pub async fn restart_local_server(&self) -> Result<(), String> {
        self.tx
            .send(SupervisorCommand::RestartSignalingServer)
            .await
            .map_err(|e| format!("재시작 실패: {}", e))
    }

    pub async fn restart_external(&self) -> Result<String, String> {
        self.ask(SupervisorCommand::RestartExternalConnection).await
    }
}

struct CollectorState {
    instance: Arc<Mutex<Option<NativeCollector>>>,
    cancel: Option<CancellationToken>,
}

pub struct Supervisor {
    signaling_handler: SignalingHandler,
    peer_manager: PeerManager,
    collector_state: CollectorState,
    offsets: Arc<Mutex<Option<TrackerConfig>>>,
    inbound_rx: mpsc::Receiver<SignalPacket>,
    collector_rx: mpsc::Receiver<CollectorMessage>,
    // (url, attempt_count) — 외부 연결 자동 재연결 채널
    reconnect_tx: mpsc::Sender<(String, u32)>,
    reconnect_rx: mpsc::Receiver<(String, u32)>,
}

impl Supervisor {
    pub fn new(offsets: Arc<Mutex<Option<TrackerConfig>>>) -> Self {
        let (inbound_tx, inbound_rx) = mpsc::channel(128);
        let (outbound_tx, outbound_rx) = mpsc::channel(128);
        let (_collector_tx, collector_rx) = mpsc::channel(128);
        let (reconnect_tx, reconnect_rx) = mpsc::channel(4);

        let signaling_handler = SignalingHandler::new(inbound_tx, outbound_rx);
        let peer_manager = PeerManager::new(outbound_tx);

        Self {
            signaling_handler,
            peer_manager,
            collector_state: CollectorState {
                instance: Arc::new(Mutex::new(None)),
                cancel: None,
            },
            offsets,
            inbound_rx,
            collector_rx,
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
                            let result = self.peer_manager.handle_new_external_client(client_id).await;
                            self.try_start_collector().await;
                            result
                        }
                        RtcSignal::PeerLeft => {
                            self.peer_manager.handle_client_disconnect(client_id).await
                        }
                        RtcSignal::NewLocalPeer => {
                            let result = self.peer_manager.handle_new_local_client(client_id).await;
                            self.try_start_collector().await;
                            result
                        }
                        _ => self.peer_manager.handle_signaling_message(event).await,
                    };

                    if let Err(e) = result {
                        log::error!("Error handling event: {}", e);
                    }
                }

                Some(msg) = self.collector_rx.recv() => {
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
                            self.detach_process().await;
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
                            let result = self.attach_process(app_handle.clone(), &proc_name).await;
                            let _ = responder.send(result);
                        }
                        SupervisorCommand::LaunchAndAttach(path, args, responder) => {
                            let result = self.do_launch_and_attach(app_handle.clone(), &path, args.as_deref()).await;
                            let _ = responder.send(result);
                        }
                        SupervisorCommand::RestartSignalingServer => {
                            let config = crate::config::load_or_default(app_handle.clone()).await;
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

    /// 게임을 실행한 뒤 이름 기반으로 붙는다. 프로세스 핸들을 직접 넘겨받는 대신
    /// `attach_process`와 동일한 경로를 재사용하되, 막 실행된 프로세스가 모듈을 로드할
    /// 시간을 벌기 위해 짧은 간격으로 재시도한다. 백엔드에 무관하게 동작한다.
    pub async fn do_launch_and_attach(
        &mut self,
        app_handle: AppHandle,
        path: &str,
        args: Option<&str>,
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            // macOS는 번들(.app) 경로와 내부 실행 파일 이름이 다를 수 있어
            // 이름 기반 자동 연결을 시도하지 않는다 (기존 동작 유지: 실행만 함).
            return crate::game_launcher::spawn_game(path, args).map_err(|e| e.to_string());
        }

        #[cfg(windows)]
        {
            if self.collector_state.instance.lock().await.is_some() {
                self.detach_process().await;
            }

            crate::game_launcher::spawn_game(path, args).map_err(|e| e.to_string())?;

            let proc_name = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| "잘못된 게임 경로입니다.".to_string())?
                .to_string();

            const MAX_TRIES: u32 = 30;
            for attempt in 0..MAX_TRIES {
                match self.attach_process(app_handle.clone(), &proc_name).await {
                    Ok(()) => return Ok(()),
                    Err(e) if attempt + 1 < MAX_TRIES => {
                        log::info!(
                            "게임 프로세스 대기 중... ({}/{}): {}",
                            attempt + 1,
                            MAX_TRIES,
                            e
                        );
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                    Err(e) => return Err(e),
                }
            }
            Err("게임 시작 후 연결 시간 초과 (60초)".to_string())
        }
    }

    pub async fn attach_process(
        &mut self,
        app_handle: AppHandle,
        proc_name: &str,
    ) -> Result<(), String> {
        if self.collector_state.instance.lock().await.is_some() {
            log::info!("Process is already attached.");
            return Ok(());
        }

        let cache_dir = app_handle
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?;

        match NativeCollector::new(proc_name, cache_dir).await {
            Ok(collector) => {
                *self.collector_state.instance.lock().await = Some(collector);
                log::info!("Process attached successfully.");
                self.try_start_collector().await;
                app_state::mutate_global_state(&app_handle, |s| {
                    s.proc_state = app_state::PROC_ATTACHED
                });
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    pub async fn detach_process(&mut self) {
        log::info!("Detaching from process by external signal.");
        self.try_stop_collector().await;
        *self.collector_state.instance.lock().await = None;
    }

    async fn try_start_collector(&mut self) {
        if self.collector_state.instance.lock().await.is_some()
            && self.collector_state.cancel.is_none()
        {
            log::info!("Conditions met. Starting collection loop.");
            let cancel = CancellationToken::new();
            self.collector_state.cancel = Some(cancel.clone());

            let (pm_tx, pm_rx) = mpsc::channel(100);
            self.collector_rx = pm_rx;

            tokio::spawn(collection_loop(
                self.collector_state.instance.clone(),
                pm_tx,
                cancel,
                self.offsets.clone(),
            ));
        }
    }

    async fn try_stop_collector(&mut self) {
        if let Some(cancel) = self.collector_state.cancel.take() {
            log::info!("Stopping collection loop.");
            cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_channel_reads_internal_error() {
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let handle = SupervisorHandle::new(tx);
        assert_eq!(
            handle.attach("x".into()).await,
            Err("앱 내부 오류: channel closed".to_string())
        );
        assert_eq!(
            handle.restart_external().await,
            Err("앱 내부 오류: channel closed".to_string())
        );
        assert_eq!(
            handle.restart_local_server().await,
            Err("재시작 실패: channel closed".to_string())
        );
    }

    #[tokio::test]
    async fn dropped_reply_reads_internal_error() {
        let (tx, mut rx) = mpsc::channel(1);
        let handle = SupervisorHandle::new(tx);
        let ask = tokio::spawn(async move { handle.attach("x".into()).await });
        drop(rx.recv().await); // the command, with its reply sender, is dropped
        assert_eq!(
            ask.await.unwrap(),
            Err("앱 내부 오류: channel closed".to_string())
        );
    }
}
