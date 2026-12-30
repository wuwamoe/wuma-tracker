pub mod backend;
pub mod offset_loader;
pub mod offsets;

use crate::collector::backend::NativeError;
use crate::collector::backend::ProcessBackend;
use crate::collector::offsets::TrackerConfig;
use crate::metrics::PollOutcome;
use crate::platform::PlatformProc;
use crate::protocol::PlayerInfo;

#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("Native process tracking is supported only on Windows and macOS.");
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

pub enum CollectorMessage {
    Data(PlayerInfo),
    TransientError(String),
    Terminated,
    BackendLabel(String),
    /// A hotkey was pressed (`platform/windows/hotkey.rs`, `platform/macos/hotkey.rs`).
    CheckNearest,
    ViewNearest,
}

/// OS별 게임 프로세스 래퍼.
///
/// attach와 좌표 조회를 구분하지 않는다 — `PlatformProc::poll()` 한 번이 "이미 붙어
/// 있으면 읽고, 아니면 다시 찾아서 읽는" 것까지 전부 처리한다. 여기서는 그 결과를
/// `NativeError::ProcessTerminated` 여부만으로 Disconnected/Connected 두 상태로만
/// 나눠 다룬다.
pub struct NativeCollector<B: ProcessBackend = PlatformProc> {
    proc: B,
}

impl NativeCollector {
    pub async fn new(proc_name: &str, cache_dir: PathBuf) -> Result<Self> {
        let proc_name = proc_name.to_string();
        let proc =
            tokio::task::spawn_blocking(move || PlatformProc::new(&proc_name, cache_dir)).await??;
        Ok(Self { proc })
    }

    #[cfg(target_os = "macos")]
    pub fn pid(&self) -> i32 {
        self.proc.pid()
    }
}

pub async fn collection_loop<B: ProcessBackend + Send + 'static>(
    collector_arc: Arc<Mutex<Option<NativeCollector<B>>>>,
    pm_tx: mpsc::Sender<CollectorMessage>,
    cancel: CancellationToken,
    offsets_arc: Arc<Mutex<Option<TrackerConfig>>>,
) {
    let mut reported_offset: Option<String> = None;
    let mut last_error_emit: Option<std::time::Instant> = None;
    loop {
        let offsets_snapshot = offsets_arc.lock().await.as_ref().map(|c| c.offsets.clone());

        let (result, diagnostics) = {
            let mut collector_opt_guard = collector_arc.lock().await;
            let Some(collector) = &mut *collector_opt_guard else {
                log::info!("Collection loop exiting: collector is None");
                break;
            };

            // QUIRK(WUMA-64): Windows waits for offsets too, although the
            // driver backend ignores them.
            let result = match &offsets_snapshot {
                Some(offsets) => {
                    // Timed for the `metrics` log line (WUMA-143): atomics only.
                    let started = std::time::Instant::now();
                    let result = collector.proc.poll(offsets);
                    let outcome = match &result {
                        Ok(_) => PollOutcome::Ok,
                        Err(NativeError::PointerChainError { .. }) => PollOutcome::Unresolved,
                        Err(_) => PollOutcome::Failed,
                    };
                    crate::metrics::POLLS.record(started.elapsed(), outcome);
                    result
                }
                None => Err(NativeError::PointerChainError {
                    message: "오프셋 데이터를 불러오는 중입니다...".to_string(),
                }),
            };
            let diagnostics = collector.proc.label();
            (result, diagnostics)
        };

        match result {
            Ok(loc) => {
                last_error_emit = None;
                if reported_offset.as_deref() != Some(diagnostics.as_str()) {
                    if pm_tx
                        .send(CollectorMessage::BackendLabel(diagnostics.clone()))
                        .await
                        .is_err()
                    {
                        log::info!("Collection loop exiting: no receiver");
                        break;
                    }
                    reported_offset = Some(diagnostics);
                }
                if pm_tx.send(CollectorMessage::Data(loc)).await.is_err() {
                    log::info!("Collection loop exiting: no receiver");
                    break;
                }
            }

            // 대상 프로세스 자체가 없다는 신호만 "연결 해제"로 취급한다.
            Err(NativeError::ProcessTerminated) => {
                log::info!("Collection loop exiting: process is terminated");
                let _ = pm_tx.send(CollectorMessage::Terminated).await;
                break;
            }

            // 그 외 모든 오류(드라이버 불가, 포인터 체인 실패 등)는 연결은 유지된
            // 채로의 일시적 오류로 간주한다 (5초에 1번만 전송).
            Err(e) => {
                let should_emit =
                    last_error_emit.map_or(true, |t| t.elapsed() >= Duration::from_secs(5));
                if should_emit {
                    last_error_emit = Some(std::time::Instant::now());
                    log::warn!("collect: {}", e);
                    if pm_tx
                        .send(CollectorMessage::TransientError(
                            e.user_message().to_string(),
                        ))
                        .await
                        .is_err()
                    {
                        log::info!("collect loop: no receiver");
                        break;
                    }
                }
            }
        }

        tokio::select! {
            _ = cancel.cancelled() => {
                log::info!("Collection loop exiting: exit signal received");
                break;
            }
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collector::offsets::{GWorldScanConfig, WuwaOffset};
    use std::collections::VecDeque;

    struct FakeBackend {
        results: VecDeque<Result<PlayerInfo, NativeError>>,
    }

    impl ProcessBackend for FakeBackend {
        fn poll(&mut self, _offsets: &[WuwaOffset]) -> Result<PlayerInfo, NativeError> {
            self.results
                .pop_front()
                .unwrap_or(Err(NativeError::ProcessTerminated))
        }

        fn label(&self) -> String {
            "fake".to_string()
        }
    }

    fn sample() -> PlayerInfo {
        PlayerInfo {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            pitch: 0.0,
            yaw: 0.0,
            roll: 0.0,
            world: None,
        }
    }

    fn offsets() -> Arc<Mutex<Option<TrackerConfig>>> {
        Arc::new(Mutex::new(Some(TrackerConfig {
            last_updated: "test".into(),
            gworld_scan: GWorldScanConfig::default(),
            offsets: vec![],
        })))
    }

    /// Runs the loop to completion and returns every message it sent.
    async fn run(
        results: Vec<Result<PlayerInfo, NativeError>>,
        offsets: Arc<Mutex<Option<TrackerConfig>>>,
    ) -> Vec<CollectorMessage> {
        let collector = Arc::new(Mutex::new(Some(NativeCollector {
            proc: FakeBackend {
                results: results.into(),
            },
        })));
        let (tx, mut rx) = mpsc::channel(128);
        collection_loop(collector, tx, CancellationToken::new(), offsets).await;
        let mut out = Vec::new();
        while let Ok(m) = rx.try_recv() {
            out.push(m);
        }
        out
    }

    fn kinds(msgs: &[CollectorMessage]) -> Vec<String> {
        msgs.iter()
            .map(|m| match m {
                CollectorMessage::Data(_) => "data".to_string(),
                CollectorMessage::TransientError(e) => format!("error:{e}"),
                CollectorMessage::Terminated => "terminated".to_string(),
                CollectorMessage::BackendLabel(l) => format!("label:{l}"),
                CollectorMessage::CheckNearest => "check-nearest".to_string(),
                CollectorMessage::ViewNearest => "view-nearest".to_string(),
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn label_once_then_data_then_terminated() {
        let msgs = run(vec![Ok(sample()), Ok(sample()), Ok(sample())], offsets()).await;
        assert_eq!(
            kinds(&msgs),
            ["label:fake", "data", "data", "data", "terminated"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_error_is_reported_once() {
        let errors = (0..5)
            .map(|_| Err(NativeError::DriverUnavailable))
            .collect();
        let msgs = run(errors, offsets()).await;
        assert_eq!(
            kinds(&msgs),
            [
                "error:드라이버를 사용할 수 없습니다. 드라이버가 로드되어 있는지 확인하세요.",
                "terminated"
            ]
        );
    }

    /// WUMA-64: with no offsets loaded the loop never polls the backend, on
    /// Windows too.
    #[tokio::test(start_paused = true)]
    async fn no_offsets_reports_loading_error_wuma_64() {
        let collector = Arc::new(Mutex::new(Some(NativeCollector {
            proc: FakeBackend {
                results: vec![Ok(sample())].into(),
            },
        })));
        let (tx, mut rx) = mpsc::channel(128);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(collection_loop(
            collector,
            tx,
            cancel.clone(),
            Arc::new(Mutex::new(None)),
        ));
        let first = rx.recv().await.unwrap();
        assert_eq!(kinds(&[first]), ["error:메모리 읽기 실패"]);
        cancel.cancel();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_exits() {
        let collector = Arc::new(Mutex::new(Some(NativeCollector {
            proc: FakeBackend {
                results: std::iter::repeat_with(|| Ok(sample())).take(1000).collect(),
            },
        })));
        let (tx, _rx) = mpsc::channel(4096);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(collection_loop(collector, tx, cancel.clone(), offsets()));
        cancel.cancel();
        task.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn dropped_receiver_exits() {
        let msgs_rx_dropped = {
            let collector = Arc::new(Mutex::new(Some(NativeCollector {
                proc: FakeBackend {
                    results: std::iter::repeat_with(|| Ok(sample())).take(1000).collect(),
                },
            })));
            let (tx, rx) = mpsc::channel(1);
            drop(rx);
            collection_loop(collector, tx, CancellationToken::new(), offsets()).await;
            true
        };
        assert!(msgs_rx_dropped);
    }

    #[tokio::test(start_paused = true)]
    async fn collector_none_exits() {
        let collector: Arc<Mutex<Option<NativeCollector<FakeBackend>>>> =
            Arc::new(Mutex::new(None));
        let (tx, mut rx) = mpsc::channel(4);
        collection_loop(collector, tx, CancellationToken::new(), offsets()).await;
        assert!(rx.try_recv().is_err());
    }
}
