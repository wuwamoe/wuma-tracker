use crate::collector::offsets::WuwaOffset;
use crate::protocol::PlayerInfo;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum NativeError {
    #[error("proc_terminated")]
    ProcessTerminated,

    #[error("{message}")]
    PointerChainError { message: String },

    #[error("{message}")]
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    ValueReadError { message: String },

    #[error("driver_unavailable")]
    #[cfg_attr(not(windows), allow(dead_code))]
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

/// 프로세스 백엔드가 노출해야 하는 유일한 액션.
///
/// "프로세스에 붙기"와 "좌표 읽기"를 분리하지 않는다 — attach는 백엔드 내부에서
/// 알아서 처리하고(이미 붙어 있으면 재사용, 아니면 다시 찾는 식), 외부(collector)는
/// 반환된 에러의 종류만으로 상태를 판단한다:
/// - `NativeError::ProcessTerminated`: 대상 프로세스 자체가 없음 → 연결 해제로 취급.
/// - 그 외 모든 에러: 프로세스는 여전히 붙어 있는 것으로 간주하는 일시적 오류.
pub trait ProcessBackend {
    fn poll(&mut self, offsets: &[WuwaOffset]) -> Result<PlayerInfo, NativeError>;

    /// UI에 표시할 진단 라벨 (어떤 오프셋/방식으로 값을 찾았는지)
    fn label(&self) -> String;
}

#[cfg(test)]
mod native_error_tests {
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
