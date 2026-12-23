//! The local WebSocket server wuwa-maps connects to on this PC (route `/`).

use super::{SignalingHandler, WsRouteInfo};
use crate::app_state::{self, StateHandle};
use crate::protocol::{RtcSignal, SERVER_ID, SignalPacket};
use axum::Router;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::response::IntoResponse;
use axum::routing::get;
use futures::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

struct LocalAxumState {
    inbound_tx: Arc<mpsc::Sender<SignalPacket>>,
    routes: Arc<Mutex<HashMap<String, WsRouteInfo>>>,
}

impl SignalingHandler {
    pub async fn restart_local_server(
        &mut self,
        state: StateHandle,
        ip: String,
        port: u16,
    ) -> Result<(), String> {
        if let Some(cancel) = self.server_cancel.take() {
            log::info!(
                "Restarting signaling server. Sending shutdown signal to the old instance..."
            );
            cancel.cancel();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        match self.start_local_server_impl(ip, port).await {
            Ok(addr) => {
                state.mutate(|s| {
                    s.server_state = app_state::SERVER_LISTENING;
                    s.connection_url = Some(addr.clone());
                });
            }
            Err(err) => {
                state.mutate(|s| {
                    s.server_state = app_state::SERVER_DOWN;
                    s.connection_url = None;
                });
                return Err(err);
            }
        };
        // QUIRK(WUMA-65): the outbound router starts only after a successful
        // local bind, so external signaling waits on the local server.
        self.start_outbound_router().await;
        Ok(())
    }

    async fn start_local_server_impl(&mut self, ip: String, port: u16) -> Result<String, String> {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);
        let listener = tokio::net::TcpListener::bind(&format!("{}:{}", ip, port))
            .await
            .map_err(|e| format!("통신 서버 시작 실패: {}", e))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("로컬 주소를 확인하는데 실패했습니다: {}", e))?
            .to_string();
        log::info!("listening on {}", addr);

        let app = Router::new()
            .route("/", get(Self::websocket_handler))
            .with_state(Arc::new(LocalAxumState {
                inbound_tx: self.inbound_tx.clone(),
                routes: self.routes.clone(),
            }))
            .layer(cors);

        let cancel = CancellationToken::new();
        self.server_cancel = Some(cancel.clone());

        tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move { cancel.cancelled().await })
                .await
                // QUIRK(WUMA-75): a serve error panics the task silently.
                .unwrap();
        });
        Ok(addr)
    }

    async fn websocket_handler(
        ws: WebSocketUpgrade,
        State(state): State<Arc<LocalAxumState>>,
    ) -> impl IntoResponse {
        log::info!("client connected");
        ws.on_upgrade(|socket| Self::websocket(socket, state))
    }

    async fn websocket(stream: WebSocket, state: Arc<LocalAxumState>) {
        let client_id = Uuid::new_v4().to_string();
        let (mut ws_sender, mut ws_receiver) = stream.split();

        let (tx, mut rx) = mpsc::channel::<RtcSignal>(100);

        state
            .routes
            .lock()
            .await
            .insert(client_id.clone(), WsRouteInfo::Local(tx));

        if let Err(e) = state
            .inbound_tx
            .send(SignalPacket {
                from: client_id.clone(),
                to: SERVER_ID.to_string(),
                msg: RtcSignal::NewLocalPeer,
            })
            .await
        {
            log::error!("[{}] Failed to send NewClient signal: {}", client_id, e);
            state.routes.lock().await.remove(&client_id);
            return;
        }
        log::info!("[{}] New client registered.", client_id);

        loop {
            tokio::select! {
                Some(signal) = rx.recv() => {
                    if let Ok(json) = serde_json::to_string(&signal) {
                        if ws_sender.send(Message::Text(json.into())).await.is_err() {
                            log::warn!("[{}] Failed to send message to websocket, client likely disconnected.", client_id);
                            break;
                        }
                    }
                }
                // QUIRK(WUMA-71): a None or Err from the socket falls through to
                // `else`, but only when rx is also idle.
                Some(Ok(message)) = ws_receiver.next() => {
                    match message {
                        Message::Text(text) => {
                            if let Ok(msg) = serde_json::from_slice::<RtcSignal>(text.as_bytes()) {
                                if state.inbound_tx.send(SignalPacket { from: client_id.clone(), to: SERVER_ID.to_string(), msg }).await.is_err() {
                                    log::error!("[{}] Failed to send Message signal.", client_id);
                                }
                            }
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                else => break,
            }
        }

        state.routes.lock().await.remove(&client_id);
        if state
            .inbound_tx
            .send(SignalPacket {
                from: client_id.clone(),
                to: SERVER_ID.to_string(),
                msg: RtcSignal::PeerLeft,
            })
            .await
            .is_err()
        {
            log::error!("[{}] Failed to send Disconnected signal.", client_id);
        }
        log::info!("[{}] Client disconnected and cleaned up.", client_id);
    }
}

/// Local WebSocket path end to end (spec 0015, S5): SignalingHandler and
/// PeerManager wired as Supervisor::new does, a real socket on port 0.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer_manager::PeerManager;
    use crate::protocol::PlayerInfo;
    use tokio::time::timeout;
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    const WAIT: Duration = Duration::from_secs(2);

    async fn setup() -> (
        SignalingHandler,
        PeerManager,
        mpsc::Receiver<SignalPacket>,
        String,
    ) {
        let (inbound_tx, inbound_rx) = mpsc::channel(128);
        let (outbound_tx, outbound_rx) = mpsc::channel(128);
        let mut handler = SignalingHandler::new(inbound_tx, outbound_rx);
        let peers = PeerManager::new(outbound_tx);
        let addr = handler
            .start_local_server_impl("127.0.0.1".to_string(), 0)
            .await
            .unwrap();
        handler.start_outbound_router().await;
        (handler, peers, inbound_rx, addr)
    }

    async fn next_inbound(rx: &mut mpsc::Receiver<SignalPacket>) -> SignalPacket {
        timeout(WAIT, rx.recv())
            .await
            .expect("inbound timeout")
            .expect("channel closed")
    }

    async fn next_text<S>(ws: &mut S) -> String
    where
        S: StreamExt<Item = Result<TungsteniteMessage, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        loop {
            match timeout(WAIT, ws.next())
                .await
                .expect("frame timeout")
                .unwrap()
                .unwrap()
            {
                TungsteniteMessage::Text(t) => return t.to_string(),
                _ => continue,
            }
        }
    }

    #[tokio::test]
    async fn local_client_lifecycle() {
        let (_handler, mut peers, mut inbound, addr) = setup().await;
        let (mut ws, _) = connect_async(format!("ws://{}/", addr)).await.unwrap();

        // Connecting announces a new local peer with a fresh id.
        let hello = next_inbound(&mut inbound).await;
        assert!(matches!(hello.msg, RtcSignal::NewLocalPeer));
        assert_eq!(hello.to, SERVER_ID);
        assert!(Uuid::parse_str(&hello.from).is_ok());
        let client_id = hello.from;

        // The supervisor answers with a local offer: a bare RtcSignal frame.
        peers
            .handle_new_local_client(client_id.clone())
            .await
            .unwrap();
        assert_eq!(next_text(&mut ws).await, r#"{"type":"local-offer"}"#);

        // Position samples arrive as data frames.
        let info = PlayerInfo {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            pitch: 0.0,
            yaw: 0.0,
            roll: 0.0,
            world: None,
        };
        peers.broadcast_data(&info).await.unwrap();
        assert_eq!(
            next_text(&mut ws).await,
            r#"{"type":"data","data":{"x":1.0,"y":2.0,"z":3.0,"pitch":0.0,"yaw":0.0,"roll":0.0}}"#
        );

        // A hotkey press arrives as a bare frame.
        peers.send_hotkey(RtcSignal::CheckNearest).await;
        assert_eq!(next_text(&mut ws).await, r#"{"type":"check-nearest"}"#);
        peers.send_hotkey(RtcSignal::ViewNearest).await;
        assert_eq!(next_text(&mut ws).await, r#"{"type":"view-nearest"}"#);

        // A Close frame produces PeerLeft for the same client.
        ws.close(Some(CloseFrame {
            code: CloseCode::Normal,
            reason: "".into(),
        }))
        .await
        .unwrap();
        let bye = next_inbound(&mut inbound).await;
        assert!(matches!(bye.msg, RtcSignal::PeerLeft));
        assert_eq!(bye.from, client_id);
    }

    #[tokio::test]
    async fn other_paths_are_not_upgraded() {
        let (_handler, _peers, _inbound, addr) = setup().await;
        assert!(connect_async(format!("ws://{}/other", addr)).await.is_err());
    }

    #[tokio::test]
    async fn packet_to_unknown_client_is_dropped() {
        let (_handler, mut peers, mut inbound, addr) = setup().await;
        // A local peer the router has never seen: its LocalOffer has no route.
        peers
            .handle_new_local_client("nobody".to_string())
            .await
            .unwrap();

        // The router keeps working for a real client afterwards.
        let (mut ws, _) = connect_async(format!("ws://{}/", addr)).await.unwrap();
        let hello = next_inbound(&mut inbound).await;
        peers.handle_new_local_client(hello.from).await.unwrap();
        assert_eq!(next_text(&mut ws).await, r#"{"type":"local-offer"}"#);
    }
}
