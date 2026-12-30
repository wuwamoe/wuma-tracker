//! Signaling for viewers: a local WebSocket server for wuwa-maps on this
//! PC (local_server.rs) and a client to wuma-concourse for external rooms
//! (external.rs). The outbound router below sends each packet to whichever
//! transport the receiving client came in on.
//!
//! Connected clients are tracked twice: `routes` here (route per
//! client) and the peer table in PeerManager. They are kept in step only by
//! the PeerLeft/NewPeer events (WUMA-72).

mod external;
mod local_server;
pub(crate) mod room_code;

use external::ExternalSession;
pub(crate) use external::{MAX_RECONNECT_ATTEMPTS, concourse_url, room_code_from_url};

use crate::logging::LogLimiter;
use crate::protocol::{RtcSignal, SignalPacket};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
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
    inbound_tx: Arc<mpsc::Sender<SignalPacket>>,
    outbound_rx: Option<mpsc::Receiver<SignalPacket>>,
    routes: Arc<Mutex<HashMap<String, WsRouteInfo>>>,
    external_session: Arc<Mutex<Option<ExternalSession>>>,
}

impl SignalingHandler {
    pub fn new(
        inbound_tx: mpsc::Sender<SignalPacket>,
        outbound_rx: mpsc::Receiver<SignalPacket>,
    ) -> Self {
        Self {
            server_cancel: None,
            inbound_tx: Arc::new(inbound_tx),
            outbound_rx: Some(outbound_rx),
            external_session: Arc::new(Mutex::new(None)),
            routes: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn start_outbound_router(&mut self) {
        if let Some(mut rx) = self.outbound_rx.take() {
            let routes = self.routes.clone();
            let external_session = self.external_session.clone();
            tokio::spawn(async move {
                // A peer left in the peer table without a route (WUMA-72)
                // would otherwise warn on every broadcast, 10 times a second.
                let mut no_route_warn = LogLimiter::new(Duration::from_secs(5));
                while let Some(SignalPacket { from, to, msg }) = rx.recv().await {
                    let route_info_map = routes.lock().await;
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
                    } else if no_route_warn.allow() {
                        log::warn!("No route found for client ID: {}", to);
                    }
                }
            });
        } else {
            log::warn!("Command processor already started.");
        }
    }
}
