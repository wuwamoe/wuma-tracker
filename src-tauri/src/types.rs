use anyhow::Result;
use futures::channel::mpsc as futures_mpsc;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use tokio_util::sync::CancellationToken;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::peer_connection::RTCPeerConnection;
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

#[repr(C)]
#[derive(Copy, Clone, serde::Serialize)]
pub struct FIntVector {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[repr(C)]
#[derive(Copy, Clone, serde::Serialize)]
pub struct FTransformDouble {
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub rot_w: f32,
    pub loc_x: f32,
    pub loc_y: f32,
    pub loc_z: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub scale_z: f32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalStorageConfig {
    pub ip: Option<String>,
    pub port: Option<u16>,
    pub use_secure_connection: Option<bool>,
    pub auto_attach_enabled: Option<bool>,
    pub start_in_tray: Option<bool>,
    pub game_path: Option<String>,
    pub launch_args: Option<String>,
    pub graphics_preset: Option<String>,
    /// 연결된 게임이 종료되면 트래커도 함께 종료한다 (기본: 꺼짐).
    pub exit_with_game: Option<bool>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug)]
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
}

#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct SignalPacket {
    pub from: String,
    pub to: String,
    pub msg: RtcSignal,
}

#[derive(Error, Debug)]
pub enum NativeError {
    #[error("proc_terminated")]
    ProcessTerminated,

    #[error("{message}")]
    PointerChainError { message: String },

    #[error("{message}")]
    ValueReadError { message: String },

    #[error("driver_unavailable")]
    DriverUnavailable,
}

impl NativeError {
    /// 프론트엔드 표시용 간결한 한국어 메시지
    pub fn user_message(&self) -> &'static str {
        match self {
            NativeError::ProcessTerminated => "게임 프로세스가 종료되었습니다.",
            NativeError::DriverUnavailable => {
                "드라이버를 사용할 수 없습니다. 드라이버가 로드되어 있는지 확인하세요."
            }
            NativeError::PointerChainError { message }
            | NativeError::ValueReadError { message } => {
                if message.contains("NULL") {
                    "게임 월드 초기화 중 (잠시 대기...)"
                } else {
                    "메모리 읽기 실패"
                }
            }
        }
    }
}

pub enum CollectorMessage {
    Data(PlayerInfo),
    TemporalError(String),
    Terminated,
    OffsetFound(String),
}

#[derive(Debug)]
pub enum SupervisorCommand {
    AttachProcess(String, oneshot::Sender<Result<(), String>>),
    LaunchAndAttach(String, Option<String>, oneshot::Sender<Result<(), String>>),
    RestartSignalingServer,
    RestartExternalConnection(oneshot::Sender<Result<String, String>>),
}

// 한 명의 클라이언트에 대한 모든 WebRTC 관련 리소스를 묶는 구조체
pub struct Peer {
    pub connection: Arc<RTCPeerConnection>,
    pub data_channel: Arc<RTCDataChannel>,
}

pub enum ManagedPeer {
    External(Peer),
    Local,
}

#[derive(Debug)]
pub enum WsRouteInfo {
    External,
    Local(mpsc::Sender<RtcSignal>),
}

#[derive(Debug)]
pub struct ExternalSession {
    pub ws_sender: futures_mpsc::UnboundedSender<TungsteniteMessage>,
    pub shutdown_handle: JoinHandle<()>,
    /// 의도적 종료 시 cancel() 호출 → 자동 재연결 방지
    pub cancel: CancellationToken,
}

impl Default for LocalStorageConfig {
    fn default() -> LocalStorageConfig {
        LocalStorageConfig {
            ip: None,
            port: None,
            use_secure_connection: None,
            auto_attach_enabled: None,
            start_in_tray: None,
            game_path: None,
            launch_args: None,
            graphics_preset: None,
            exit_with_game: None,
        }
    }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalState {
    pub proc_state: i32,
    pub server_state: i32,
    pub connection_url: Option<String>,
    pub external_connection_code: Option<String>,
    pub active_offset_name: Option<String>,
}

impl Default for GlobalState {
    fn default() -> GlobalState {
        GlobalState {
            proc_state: 0,
            server_state: 0,
            connection_url: None,
            external_connection_code: None,
            active_offset_name: None,
        }
    }
}

pub const SERVER_ID: &str = "SERVER";

// Event names the frontend listens to.
pub const EVENT_LOCATION_CHANGE: &str = "handle-location-change";
pub const EVENT_TRACKER_ERROR: &str = "handle-tracker-error";
pub const EVENT_ERROR_TOAST: &str = "report-error-toast";
pub const EVENT_GLOBAL_STATE_CHANGE: &str = "handle-global-state-change";

// GlobalState.proc_state / server_state values (numbers on the wire).
pub const PROC_DETACHED: i32 = 0;
pub const PROC_ATTACHED: i32 = 1;
pub const SERVER_DOWN: i32 = 0;
pub const SERVER_LISTENING: i32 = 1;

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(message: &str) -> NativeError {
        NativeError::PointerChainError {
            message: message.to_string(),
        }
    }

    #[test]
    fn user_message_fixed_variants() {
        assert_eq!(
            NativeError::ProcessTerminated.user_message(),
            "게임 프로세스가 종료되었습니다."
        );
        assert_eq!(
            NativeError::DriverUnavailable.user_message(),
            "드라이버를 사용할 수 없습니다. 드라이버가 로드되어 있는지 확인하세요."
        );
    }

    /// The frontend shows the doctor button when the message contains this
    /// word, so only DriverUnavailable may contain it.
    #[test]
    fn only_driver_unavailable_mentions_driver() {
        let all = [
            NativeError::ProcessTerminated,
            NativeError::DriverUnavailable,
            chain("오프셋 데이터를 불러오는 중입니다..."),
            chain("chain['APawn' 0+0 NULL]: x"),
            chain("드라이버 체인 실패 (알 수 없는 stage=9)"),
            NativeError::ValueReadError {
                message: "x".into(),
            },
        ];
        let with_word: Vec<_> = all
            .iter()
            .filter(|e| e.user_message().contains("드라이버"))
            .collect();
        assert_eq!(with_word.len(), 1);
        assert!(matches!(with_word[0], NativeError::DriverUnavailable));
    }

    #[test]
    fn user_message_reachable_chain_inputs() {
        assert_eq!(
            chain("오프셋 데이터를 불러오는 중입니다...").user_message(),
            "메모리 읽기 실패"
        );
        // Driver stage text (Windows) falls through to the generic message.
        assert_eq!(
            chain("포인터 체인 3단계 역참조 실패").user_message(),
            "메모리 읽기 실패"
        );
        // classify_ptr output (macOS chain walker).
        assert_eq!(
            chain("chain['APawn' 0+340 NULL]: e").user_message(),
            "게임 월드 초기화 중 (잠시 대기...)"
        );
        assert_eq!(
            chain("chain['APawn' 10+340 ~NULL]: e").user_message(),
            "게임 월드 초기화 중 (잠시 대기...)"
        );
        assert_eq!(
            NativeError::ValueReadError {
                message: "ftrans@1000: e".into()
            }
            .user_message(),
            "메모리 읽기 실패"
        );
    }
}
