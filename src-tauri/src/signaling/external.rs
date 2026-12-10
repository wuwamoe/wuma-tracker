//! The wuma-concourse client for external rooms: connect, ping, reconnect.

use super::{SignalingHandler, WsRouteInfo};
use crate::app_state;
use crate::protocol::{RtcSignal, SignalPacket};
use futures::StreamExt;
use futures::channel::mpsc as futures_mpsc;
use std::time::Duration;
use tauri::AppHandle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub struct ExternalSession {
    pub ws_sender: futures_mpsc::UnboundedSender<TungsteniteMessage>,
    pub shutdown_handle: JoinHandle<()>,
    /// 의도적 종료 시 cancel() 호출 → 자동 재연결 방지
    pub cancel: CancellationToken,
}

const PING_INTERVAL_SECS: u64 = 15;

/// wuma-concourse; the tracker joins a room as `role=server`.
pub(crate) const CONCOURSE_BASE_URL: &str = "wss://concourse.wuwa.moe/";

pub(crate) fn concourse_url(code: &str) -> String {
    format!("{}{}?role=server", CONCOURSE_BASE_URL, code)
}

/// The room code back out of a `concourse_url`.
pub(crate) fn room_code_from_url(url: &str) -> String {
    url.trim_end_matches("?role=server")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string()
}
pub(crate) const MAX_RECONNECT_ATTEMPTS: u32 = 3;

impl SignalingHandler {
    pub async fn connect_to_external_server(
        &self,
        app_handle: AppHandle,
        url: String,
        attempt: u32,
        reconnect_tx: mpsc::Sender<(String, u32)>,
    ) -> Result<(), String> {
        // QUIRK(WUMA-85): this lock is held across the network connect below.
        let mut external_session_guard = self.external_session.lock().await;
        if let Some(old_session) = external_session_guard.take() {
            log::info!("Shutting down previous external connection session...");
            old_session.cancel.cancel();
            old_session.shutdown_handle.abort();
        }

        let (ws_stream, _) = connect_async(&url)
            .await
            .map_err(|e| format!("외부 시그널링 서버 연결 실패: {}", e))?;

        log::info!(
            "Successfully connected to external signaling server: {}",
            url
        );

        let (ws_sender, mut ws_receiver) = ws_stream.split();
        let (unbounded_tx, unbounded_rx) = futures_mpsc::unbounded();
        let write_task = tokio::spawn(unbounded_rx.map(Ok).forward(ws_sender));

        let sh_pm_tx = self.sh_pm_tx.clone();
        let switching_table = self.switching_table.clone();
        let ping_tx = unbounded_tx.clone();

        let read_task = tokio::spawn(async move {
            let mut pong_pending = false;
            loop {
                match timeout(Duration::from_secs(PING_INTERVAL_SECS), ws_receiver.next()).await {
                    Err(_) => {
                        if pong_pending {
                            log::warn!("[External] Pong 미수신 → 연결 끊김 감지");
                            break;
                        }
                        log::debug!("[External] {}초 비활성 → Ping 전송", PING_INTERVAL_SECS);
                        if ping_tx
                            .unbounded_send(TungsteniteMessage::Ping(vec![].into()))
                            .is_err()
                        {
                            log::error!("[External] Ping 전송 실패: 연결 종료");
                            break;
                        }
                        pong_pending = true;
                    }
                    Ok(Some(Ok(msg))) => {
                        pong_pending = false;
                        match msg {
                            TungsteniteMessage::Text(text) => {
                                if let Ok(packet) = serde_json::from_str::<SignalPacket>(&text) {
                                    let client_id = packet.from.clone();
                                    match packet.msg {
                                        RtcSignal::NewPeer => {
                                            log::info!(
                                                "[External] New peer '{}' registered.",
                                                client_id
                                            );
                                            switching_table
                                                .lock()
                                                .await
                                                .insert(client_id.clone(), WsRouteInfo::External);
                                        }
                                        RtcSignal::PeerLeft => {
                                            log::info!("[External] Peer '{}' left.", client_id);
                                            switching_table.lock().await.remove(&client_id);
                                        }
                                        _ => {}
                                    }
                                    if sh_pm_tx.send(packet).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            TungsteniteMessage::Pong(_) => {
                                log::debug!("[External] Pong 수신");
                            }
                            TungsteniteMessage::Close(_) => {
                                log::info!("[External] 서버로부터 Close 수신");
                                break;
                            }
                            _ => {}
                        }
                    }
                    Ok(None) => {
                        log::info!("[External] 스트림 종료");
                        break;
                    }
                    Ok(Some(Err(e))) => {
                        log::error!("[External] 수신 오류: {}", e);
                        break;
                    }
                }
            }
        });

        let cancel = CancellationToken::new();
        let cancel_for_task = cancel.clone();

        let session_task_handle = tokio::spawn(async move {
            tokio::select! {
                _ = read_task => {}
                _ = write_task => {}
            }
            log::info!("[External] 세션 종료");
            app_state::mutate_global_state(&app_handle, |s| s.external_connection_code = None);

            // QUIRK(WUMA-72): neither the routes table nor the peer table is
            // cleared when the session ends.
            // QUIRK(WUMA-66): callers always pass attempt = 0, so the delay is
            // always 5 s and the retry count never grows.
            // 의도적 종료(cancel)가 아닌 경우에만 자동 재연결 시도
            if !cancel_for_task.is_cancelled() && attempt < MAX_RECONNECT_ATTEMPTS {
                let delay = std::cmp::min(5 * 2u64.pow(attempt), 60);
                log::info!(
                    "[External] {}초 후 재연결 시도 ({}/{})",
                    delay,
                    attempt + 1,
                    MAX_RECONNECT_ATTEMPTS
                );
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(delay)) => {
                        let _ = reconnect_tx.send((url, attempt + 1)).await;
                    }
                    _ = cancel_for_task.cancelled() => {
                        log::info!("[External] 재연결 대기 중 취소됨");
                    }
                }
            }
        });

        *external_session_guard = Some(ExternalSession {
            ws_sender: unbounded_tx,
            shutdown_handle: session_task_handle,
            cancel,
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concourse_url_matches_the_old_format() {
        let code = "ABCD1234";
        assert_eq!(
            concourse_url(code),
            format!("wss://concourse.wuwa.moe/{}?role=server", code)
        );
        assert_eq!(room_code_from_url(&concourse_url(code)), code);
    }
}
