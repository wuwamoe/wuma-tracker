//! Signaling for viewers: a local WebSocket server for wuwa-maps on this
//! PC (local_server.rs) and a client to wuma-concourse for external rooms
//! (external.rs). The outbound router below sends each packet to whichever
//! transport the receiving client came in on.
//!
//! Connected clients are tracked twice: `switching_table` here (route per
//! client) and the peer table in PeerManager. They are kept in step only by
//! the PeerLeft/NewPeer events (WUMA-72).

mod external;
mod local_server;
pub(crate) mod room_code;

use external::ExternalSession;
pub(crate) use external::{MAX_RECONNECT_ATTEMPTS, concourse_url, room_code_from_url};

use crate::protocol::{RtcSignal, SignalPacket};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub enum WsRouteInfo {
    External,
    Local(mpsc::Sender<RtcSignal>),
}

pub(crate) struct SignalingHandler {
    server_cancel: Option<CancellationToken>,
    sh_pm_tx: Arc<mpsc::Sender<SignalPacket>>,
    pm_sh_rx: Option<mpsc::Receiver<SignalPacket>>,
    switching_table: Arc<Mutex<HashMap<String, WsRouteInfo>>>,
    external_session: Arc<Mutex<Option<ExternalSession>>>,
}

impl SignalingHandler {
    pub fn new(
        sh_pm_tx: mpsc::Sender<SignalPacket>,
        pm_sh_rx: mpsc::Receiver<SignalPacket>,
    ) -> Self {
        Self {
            server_cancel: None,
            sh_pm_tx: Arc::new(sh_pm_tx),
            pm_sh_rx: Some(pm_sh_rx),
            external_session: Arc::new(Mutex::new(None)),
            switching_table: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn start_command_processor(&mut self) {
        if let Some(mut rx) = self.pm_sh_rx.take() {
            let switching_table = self.switching_table.clone();
            let external_session = self.external_session.clone();
            tokio::spawn(async move {
                while let Some(SignalPacket { from, to, msg }) = rx.recv().await {
                    let route_info_map = switching_table.lock().await;
                    if let Some(route_info) = route_info_map.get(&to) {
                        match route_info {
                            WsRouteInfo::Local(local_sender) => {
                                let sender = local_sender.clone();
                                drop(route_info_map);
                                let _ = sender.send(msg).await;
                            }
                            WsRouteInfo::External => {
                                let external_session_locked = external_session.lock().await;
                                drop(route_info_map);
                                if let Some(session) = &*external_session_locked {
                                    let packet = SignalPacket { from, to, msg };
                                    if let Ok(packet_str) = serde_json::to_string(&packet) {
                                        let _ = session.ws_sender.unbounded_send(
                                            TungsteniteMessage::Text(packet_str.into()),
                                        );
                                    }
                                }
                            }
                        }
                    } else {
                        log::warn!("No route found for client ID: {}", to);
                    }
                }
            });
        } else {
            log::warn!("Command processor already started.");
        }
    }
}
