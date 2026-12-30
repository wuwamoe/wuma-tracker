//! The game-process side of the supervisor: the collector instance, its
//! cancel token, the offsets it reads and the channel its messages arrive on.

use crate::app_state;
use crate::collector::CollectorMessage;
use crate::collector::offsets::TrackerConfig;
use crate::collector::{NativeCollector, collection_loop};
use crate::config::LocalStorageConfig;
#[cfg(windows)]
use crate::platform::windows::hotkey::{self, Hotkeys};
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

pub(super) struct Tracking {
    instance: Arc<Mutex<Option<NativeCollector>>>,
    cancel: Option<CancellationToken>,
    offsets: Arc<Mutex<Option<TrackerConfig>>>,
    collector_rx: mpsc::Receiver<CollectorMessage>,
    #[cfg(windows)]
    hotkeys: Hotkeys,
}

impl Tracking {
    pub(super) fn new(offsets: Arc<Mutex<Option<TrackerConfig>>>) -> Self {
        // Replaced on every collector start; until then recv() yields None at
        // once, which disables its select! arm.
        let (_collector_tx, collector_rx) = mpsc::channel(128);
        Self {
            instance: Arc::new(Mutex::new(None)),
            cancel: None,
            offsets,
            collector_rx,
            #[cfg(windows)]
            hotkeys: Hotkeys::default(),
        }
    }

    /// Takes over the settings a running watcher can pick up.
    pub(super) fn apply_config(&self, app_handle: &AppHandle, config: &LocalStorageConfig) {
        #[cfg(windows)]
        {
            let _ = app_handle;
            self.hotkeys.set(config);
        }
        #[cfg(target_os = "macos")]
        crate::platform::macos::hotkey::apply_config(app_handle, config);
    }

    /// The next collector message, for the supervisor's select! arm.
    pub(super) async fn recv(&mut self) -> Option<CollectorMessage> {
        self.collector_rx.recv().await
    }

    /// 게임을 실행한 뒤 이름 기반으로 붙는다. 프로세스 핸들을 직접 넘겨받는 대신
    /// `attach`와 동일한 경로를 재사용하되, 막 실행된 프로세스가 모듈을 로드할
    /// 시간을 벌기 위해 짧은 간격으로 재시도한다. 백엔드에 무관하게 동작한다.
    // macOS only spawns the game, so app_handle goes unused there.
    #[cfg_attr(target_os = "macos", allow(unused_variables))]
    pub(super) async fn launch_and_attach(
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
            if self.instance.lock().await.is_some() {
                self.detach().await;
            }

            crate::game_launcher::spawn_game(path, args).map_err(|e| e.to_string())?;

            let proc_name = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| "잘못된 게임 경로입니다.".to_string())?
                .to_string();

            // QUIRK(WUMA-85): this retry runs inline in the supervisor loop, so
            // nothing else is handled for up to 60 s.
            const MAX_TRIES: u32 = 30;
            for attempt in 0..MAX_TRIES {
                match self.attach(app_handle.clone(), &proc_name).await {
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

    pub(super) async fn attach(
        &mut self,
        app_handle: AppHandle,
        proc_name: &str,
    ) -> Result<(), String> {
        if self.instance.lock().await.is_some() {
            log::info!("Process is already attached.");
            return Ok(());
        }

        let cache_dir = app_handle
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?;

        match NativeCollector::new(proc_name, cache_dir).await {
            Ok(collector) => {
                *self.instance.lock().await = Some(collector);
                log::info!("Process attached successfully.");
                self.apply_config(
                    &app_handle,
                    &crate::config::load_or_default(app_handle.clone()).await,
                );
                self.try_start_collector(&app_handle).await;
                app_state::mutate_global_state(&app_handle, |s| {
                    s.proc_state = app_state::PROC_ATTACHED
                });
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    // QUIRK(WUMA-69): callers other than the Terminated arm leave proc_state
    // as is, and nothing clears active_offset_name.
    pub(super) async fn detach(&mut self) {
        log::info!("Detaching from process by external signal.");
        self.try_stop_collector().await;
        *self.instance.lock().await = None;
    }

    // Windows does not need app_handle when starting the hotkey watcher.
    #[cfg_attr(windows, allow(unused_variables))]
    pub(super) async fn try_start_collector(&mut self, app_handle: &AppHandle) {
        if self.cancel.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        let game_pid = {
            let guard = self.instance.lock().await;
            let Some(collector) = guard.as_ref() else {
                return;
            };
            collector.pid()
        };
        #[cfg(not(target_os = "macos"))]
        if self.instance.lock().await.is_none() {
            return;
        }

        log::info!("Conditions met. Starting collection loop.");
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());

        let (pm_tx, pm_rx) = mpsc::channel(100);
        self.collector_rx = pm_rx;

        #[cfg(windows)]
        tokio::spawn(hotkey::watch(
            self.hotkeys.clone(),
            pm_tx.clone(),
            cancel.clone(),
        ));
        #[cfg(target_os = "macos")]
        {
            let session_id = crate::platform::macos::hotkey::set_active_session(
                app_handle,
                game_pid,
                pm_tx.clone(),
            );
            let cancel_hotkey = cancel.clone();
            let hotkey_app = app_handle.clone();
            tokio::spawn(async move {
                cancel_hotkey.cancelled().await;
                crate::platform::macos::hotkey::clear_active_session(&hotkey_app, session_id);
            });
        }
        tokio::spawn(collection_loop(
            self.instance.clone(),
            pm_tx,
            cancel,
            self.offsets.clone(),
        ));
    }

    async fn try_stop_collector(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            log::info!("Stopping collection loop.");
            cancel.cancel();
        }
    }
}
