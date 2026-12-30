use crate::logging::LogLimiter;
use crate::protocol::{PlayerInfo, RtcSignal, SERVER_ID, SignalPacket};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use webrtc::api::APIBuilder;
use webrtc::data_channel::RTCDataChannel;
use webrtc::data_channel::data_channel_state::RTCDataChannelState;
use webrtc::ice_transport::ice_candidate::RTCIceCandidate;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;

// 한 명의 클라이언트에 대한 모든 WebRTC 관련 리소스를 묶는 구조체
pub struct Peer {
    pub connection: Arc<RTCPeerConnection>,
    pub data_channel: Arc<RTCDataChannel>,
}

pub enum ManagedPeer {
    External(Peer),
    Local,
}

/// Public STUN servers offered to external peers.
const STUN_SERVERS: [&str; 2] = [
    "stun:stun1.l.google.com:19302",
    "stun:stun.cloudflare.com:3478",
];
/// Label of the data channel wuwa-maps listens on.
const DATA_CHANNEL_LABEL: &str = "data";

pub(crate) struct PeerManager {
    peers: HashMap<String, ManagedPeer>,
    outbound_tx: mpsc::Sender<SignalPacket>,
    /// A peer whose send keeps failing would otherwise warn on every
    /// broadcast, 10 times a second.
    local_send_warn: LogLimiter,
    external_send_warn: LogLimiter,
}

/// At most one send warning per transport in this long.
const SEND_WARN_EVERY: Duration = Duration::from_secs(5);

impl PeerManager {
    pub fn new(outbound_tx: mpsc::Sender<SignalPacket>) -> Self {
        Self {
            peers: HashMap::new(),
            outbound_tx,
            local_send_warn: LogLimiter::new(SEND_WARN_EVERY),
            external_send_warn: LogLimiter::new(SEND_WARN_EVERY),
        }
    }

    /// (local, external) peers in the table.
    fn counts(&self) -> (usize, usize) {
        let local = self
            .peers
            .values()
            .filter(|p| matches!(p, ManagedPeer::Local))
            .count();
        (local, self.peers.len() - local)
    }

    /// Hands the table's size to the `metrics` log line (WUMA-143).
    fn publish_counts(&self) {
        let (local, external) = self.counts();
        crate::metrics::set_peer_counts(local, external);
    }

    pub async fn handle_signaling_message(&mut self, message: SignalPacket) -> Result<()> {
        let client_id = message.from;
        // 메시지를 처리할 대상 Peer를 찾습니다.
        let ManagedPeer::External(peer) = self.peers.get(&client_id).context(format!(
            "Received signal for non-existent peer: {}",
            client_id
        ))?
        else {
            bail!("Received signal for Local peer: {}", client_id);
        };

        match message.msg {
            RtcSignal::Answer(answer) => {
                log::info!("[{}] Received Answer.", client_id);
                // 클라이언트가 보낸 Answer를 RemoteDescription으로 설정합니다.
                peer.connection.set_remote_description(answer).await?;
            }
            RtcSignal::IceCandidate(candidate) => {
                log::info!(
                    "[{}] Received ICE Candidate: {}",
                    client_id,
                    candidate.candidate
                );
                // 클라이언트가 보낸 ICE Candidate를 추가합니다.
                peer.connection.add_ice_candidate(candidate).await?;
            }
            // Offer 등 서버가 클라이언트로부터 받아서는 안 되는 메시지 유형입니다.
            signal => {
                log::warn!(
                    "[{}] Received unexpected signal from client: {:?}",
                    client_id,
                    signal
                );
            }
        }
        Ok(())
    }

    pub async fn handle_new_local_client(&mut self, client_id: String) -> Result<()> {
        self.peers.insert(client_id.clone(), ManagedPeer::Local);
        self.publish_counts();
        let signal = SignalPacket {
            from: SERVER_ID.to_string(),
            to: client_id.clone(),
            msg: RtcSignal::LocalOffer,
        };
        if let Err(e) = self.outbound_tx.send(signal).await {
            log::error!("[{}] Failed to send Local Offer message: {}", client_id, e);
        }
        Ok(())
    }

    pub async fn handle_new_external_client(&mut self, client_id: String) -> Result<()> {
        let api = APIBuilder::new().build();
        let config = RTCConfiguration {
            ice_servers: STUN_SERVERS
                .iter()
                .map(|url| RTCIceServer {
                    urls: vec![url.to_string()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let pc = Arc::new(api.new_peer_connection(config).await?);

        // 1. ICE Candidate 생성을 감지하는 핸들러를 등록합니다.
        // PeerManager의 송신 채널(outbound_tx)을 클론하여 핸들러 내부에서 사용합니다.
        let outbound_tx = self.outbound_tx.clone();
        let client_id_clone = client_id.clone();
        pc.on_ice_candidate(Box::new(move |candidate: Option<RTCIceCandidate>| {
            // pm_sh_tx와 client_id의 소유권을 핸들러로 이동시킵니다.
            let outbound_tx = outbound_tx.clone();
            let client_id = client_id_clone.clone();
            Box::pin(async move {
                if let Some(candidate) = candidate {
                    match candidate.to_json() {
                        // to_json은 async 함수
                        Ok(candidate_init) => {
                            let signal = SignalPacket {
                                from: SERVER_ID.to_string(),
                                to: client_id.clone(),
                                msg: RtcSignal::IceCandidate(candidate_init),
                            };
                            if let Err(e) = outbound_tx.send(signal).await {
                                log::error!("[{}] Failed to send ICE candidate: {}", client_id, e);
                            }
                        }
                        Err(e) => {
                            log::error!("[{}] Failed to serialize ICE candidate: {}", client_id, e);
                        }
                    }
                }
            })
        }));

        let dc = pc.create_data_channel(DATA_CHANNEL_LABEL, None).await?;
        let new_peer = Peer {
            connection: pc.clone(),
            data_channel: dc,
        };
        let offer = pc.create_offer(None).await?;
        pc.set_local_description(offer.clone()).await?;

        self.outbound_tx
            .send(SignalPacket {
                from: SERVER_ID.to_string(),
                to: client_id.clone(),
                msg: RtcSignal::Offer(offer),
            })
            .await?;

        self.peers
            .insert(client_id, ManagedPeer::External(new_peer));
        self.publish_counts();
        Ok(())
    }

    pub async fn handle_client_disconnect(&mut self, client_id: String) -> Result<()> {
        if let Some(m_peer) = self.peers.remove(&client_id) {
            self.publish_counts();
            if let ManagedPeer::External(peer) = m_peer {
                // PeerConnection을 정상적으로 종료하여 관련 리소스를 모두 해제합니다.
                if let Err(e) = peer.connection.close().await {
                    // 종료 중 에러가 발생하더라도, 이미 맵에서 제거되었으므로 경고만 기록합니다.
                    log::warn!("[{}] Error while closing peer connection: {}", client_id, e);
                } else {
                    log::info!(
                        "[{}] Peer connection closed and resources released.",
                        client_id
                    );
                }
            }
        } else {
            // 이미 제거되었거나 존재하지 않는 클라이언트일 수 있습니다.
            log::warn!("[{}] Tried to disconnect a non-existent peer.", client_id);
        }
        Ok(())
    }

    /// Tells every local client, and only those, that a hotkey was pressed.
    pub async fn send_hotkey(&self, signal: RtcSignal) {
        for (client_id, peer) in &self.peers {
            if !matches!(peer, ManagedPeer::Local) {
                continue;
            }
            let packet = SignalPacket {
                from: SERVER_ID.to_string(),
                to: client_id.clone(),
                msg: signal.clone(),
            };
            if let Err(e) = self.outbound_tx.send(packet).await {
                log::warn!("[{}] Failed to send the hotkey press: {}", client_id, e);
            }
        }
    }

    pub async fn broadcast_data(&mut self, message: &PlayerInfo) -> Result<()> {
        let payload = serde_json::to_string(message)
            .context("DataChannel send error: could not serialize data")?;

        for (client_id, peer) in &self.peers {
            match peer {
                ManagedPeer::Local => {
                    let packet = SignalPacket {
                        from: SERVER_ID.to_string(),
                        to: client_id.clone(),
                        msg: RtcSignal::Data(message.clone()),
                    };
                    if let Err(e) = self.outbound_tx.send(packet).await
                        && self.local_send_warn.allow()
                    {
                        log::warn!(
                            "[{}] WebSocket send error, but continuing broadcast: {}",
                            client_id,
                            e
                        );
                    }
                }
                ManagedPeer::External(peer) => {
                    if peer.data_channel.ready_state() == RTCDataChannelState::Open {
                        if let Err(e) = peer.data_channel.send_text(&payload).await
                            && self.external_send_warn.allow()
                        {
                            log::warn!(
                                "[{}] DataChannel send error, but continuing broadcast: {}",
                                client_id,
                                e
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn counts_follow_joins_and_leaves() {
        let (tx, _rx) = mpsc::channel(8);
        let mut pm = PeerManager::new(tx);
        assert_eq!(pm.counts(), (0, 0));
        pm.handle_new_local_client("a".into()).await.unwrap();
        pm.handle_new_local_client("b".into()).await.unwrap();
        assert_eq!(pm.counts(), (2, 0));
        pm.handle_client_disconnect("a".into()).await.unwrap();
        assert_eq!(pm.counts(), (1, 0));
    }
}
