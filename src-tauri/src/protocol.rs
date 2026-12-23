//! Wire types. The same position sample leaves the tracker in three shapes:
//!
//! - local WebSocket (wuwa-maps on this PC): a bare `RtcSignal` frame,
//!   e.g. `{"type":"local-offer"}` or `{"type":"data","data":{...}}`;
//! - wuma-concourse (external rooms): a `SignalPacket` envelope
//!   `{"from","to","msg"}` whose `msg` is an `RtcSignal`;
//! - WebRTC data channel: a bare `PlayerInfo`.
//!
//! `NewPeer`, `PeerLeft` and `NewLocalPeer` are also used as internal events
//! between the signaling handler and the supervisor; a client can send them
//! too (WUMA-73). `contract_tests.rs` pins every shape.

use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct PlayerInfo {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    /// 로드된 월드의 짧은 이름(예: `AkiWorld_WP`). 맵 id로의 매핑은 wuwa-maps가 한다.
    /// 읽지 못했거나 이를 제공하지 않는 백엔드(macOS)에서는 `None`이고 JSON에서 빠진다.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
#[serde(tag = "type", content = "data")]
#[serde(rename_all = "kebab-case")]
pub enum RtcSignal {
    Answer(RTCSessionDescription),
    Offer(RTCSessionDescription),
    IceCandidate(RTCIceCandidateInit),
    NewPeer,
    PeerLeft,
    NewLocalPeer,
    LocalOffer,
    Data(PlayerInfo),
    /// The hotkey was pressed: check the pin nearest to the player. Sent only
    /// to local clients, so a room's host can't check pins for its viewers.
    CheckNearest,
    /// The other hotkey: open the nearest pin's description, or close the open
    /// one. Local clients only, too.
    ViewNearest,
}

#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct SignalPacket {
    pub from: String,
    pub to: String,
    pub msg: RtcSignal,
}

pub const SERVER_ID: &str = "SERVER";
