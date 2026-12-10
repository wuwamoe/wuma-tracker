use crate::collector::offsets::WuwaOffset;
use crate::protocol::PlayerInfo;
use NativeError::{PointerChainError, ValueReadError};
use std::f32::consts::PI;
use thiserror::Error;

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

/// 프로세스 백엔드가 노출해야 하는 유일한 액션.
///
/// "프로세스에 붙기"와 "좌표 읽기"를 분리하지 않는다 — attach는 백엔드 내부에서
/// 알아서 처리하고(이미 붙어 있으면 재사용, 아니면 다시 찾는 식), 외부(native_collector)는
/// 반환된 에러의 종류만으로 상태를 판단한다:
/// - `NativeError::ProcessTerminated`: 대상 프로세스 자체가 없음 → 연결 해제로 취급.
/// - 그 외 모든 에러: 프로세스는 여전히 붙어 있는 것으로 간주하는 일시적 오류.
pub trait ProcessBackend {
    fn poll(&mut self, offsets: &[WuwaOffset]) -> Result<PlayerInfo, NativeError>;

    /// UI에 표시할 진단 라벨 (어떤 오프셋/방식으로 값을 찾았는지)
    fn diagnostics(&self) -> String;
}

/// GWorld로부터 시작하는 UE 포인터 체인을 순회해 PlayerInfo를 얻는다.
/// 사용자 공간에서 직접 메모리를 읽는 백엔드(MacProc)가 사용한다. Windows는 커널
/// 드라이버(win_proc_driver.rs)가 이 순회를 자체적으로 하므로 이 헬퍼를 쓰지 않는다.
pub fn walk_pointer_chain(
    mut read_u64: impl FnMut(u64) -> Result<u64, NativeError>,
    mut read_transform: impl FnMut(u64) -> Result<FTransformDouble, NativeError>,
    mut read_ivec: impl FnMut(u64) -> Result<FIntVector, NativeError>,
    gworld: u64,
    offset: &WuwaOffset,
) -> Result<PlayerInfo, NativeError> {
    let targets = [
        ("OwningGameInstance", offset.uworld_owninggameinstance),
        ("TArray<*LocalPlayers>", offset.ugameinstance_localplayers),
        ("LocalPlayer", 0),
        ("PlayerController", offset.uplayer_playercontroller),
        ("APawn", offset.aplayercontroller_acknowlegedpawn),
        ("RootComponent", offset.aactor_rootcomponent),
    ];

    let mut last_addr = gworld;
    for (name, field_offset) in targets {
        let target = last_addr + field_offset;
        match read_u64(target) {
            Ok(v) => {
                last_addr = v;
            }
            Err(e) => {
                return Err(PointerChainError {
                    message: format!(
                        "chain['{}' {:X}+{:X} {}]: {}",
                        name,
                        last_addr,
                        field_offset,
                        classify_ptr(last_addr),
                        e
                    ),
                });
            }
        }
    }

    let transform_addr = last_addr + offset.uscenecomponent_componenttoworld;
    let location = read_transform(transform_addr).map_err(|e| ValueReadError {
        message: format!("ftrans@{:X}: {}", transform_addr, e),
    })?;

    let (roll, pitch, yaw) = quat_to_euler(
        location.rot_x,
        location.rot_y,
        location.rot_z,
        location.rot_w,
    );

    let persistent_level_addr = gworld + offset.uworld_persistentlevel;
    let persistent_level = read_u64(persistent_level_addr).map_err(|e| PointerChainError {
        message: format!("plevel@{:X}: {}", persistent_level_addr, e),
    })?;

    let world_origin_addr = persistent_level + offset.ulevel_lastworldorigin;
    let root_location = read_ivec(world_origin_addr).map_err(|e| ValueReadError {
        message: format!("worigin@{:X}: {}", world_origin_addr, e),
    })?;

    Ok(PlayerInfo {
        x: location.loc_x + (root_location.x as f32),
        y: location.loc_y + (root_location.y as f32),
        z: location.loc_z + (root_location.z as f32),
        pitch,
        yaw,
        roll,
        world: None,
    })
}

/// offset 후보들을 순회하며 `walk_pointer_chain`을 시도하고, 성공한 offset을 캐싱한다.
/// 캐싱된 offset이 있으면 그것부터 재시도하고, 실패하면 캐시를 버리고 전체 재순회한다.
pub fn select_and_walk(
    cached_offset: &mut Option<WuwaOffset>,
    offsets: &[WuwaOffset],
    mut read_gworld: impl FnMut(&WuwaOffset) -> Result<u64, NativeError>,
    mut read_u64: impl FnMut(u64) -> Result<u64, NativeError>,
    mut read_transform: impl FnMut(u64) -> Result<FTransformDouble, NativeError>,
    mut read_ivec: impl FnMut(u64) -> Result<FIntVector, NativeError>,
) -> Result<PlayerInfo, NativeError> {
    if let Some(offset) = cached_offset.clone() {
        if let Ok(gworld) = read_gworld(&offset) {
            match walk_pointer_chain(
                &mut read_u64,
                &mut read_transform,
                &mut read_ivec,
                gworld,
                &offset,
            ) {
                Ok(info) => return Ok(info),
                Err(e) => log::warn!("offset {} miss: {}", offset.name, e),
            }
        }
        *cached_offset = None;
    }

    let mut first_err: Option<NativeError> = None;
    for (i, offset) in offsets.iter().enumerate() {
        let gworld = match read_gworld(offset) {
            Ok(g) => g,
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
                continue;
            }
        };

        match walk_pointer_chain(
            &mut read_u64,
            &mut read_transform,
            &mut read_ivec,
            gworld,
            offset,
        ) {
            Ok(info) => {
                log::info!("Offset variant #{} ({}) succeeded.", i + 1, offset.name);
                *cached_offset = Some(offset.clone());
                return Ok(info);
            }
            Err(e) => {
                log::debug!("Offset variant #{} ({}) failed: {}", i + 1, offset.name, e);
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }

    Err(first_err.unwrap_or(PointerChainError {
        message: "사용 가능한 버전 값을 찾지 못했습니다.".to_string(),
    }))
}

/// 포인터 값의 타당성을 분류해 실패 원인 진단을 돕는다.
pub fn classify_ptr(p: u64) -> &'static str {
    const USERMODE_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;
    if p == 0 {
        "NULL"
    } else if p < 0x1_0000 {
        "~NULL"
    } else if p > USERMODE_MAX {
        "!canon"
    } else if p & 0xF != 0 {
        "!align"
    } else {
        "ok"
    }
}

fn quat_to_euler(x: f32, y: f32, z: f32, w: f32) -> (f32, f32, f32) {
    let sinr_cosp = 2.0 * (w * x + y * z);
    let cosr_cosp = 1.0 - 2.0 * (x * x + y * y);
    let roll = sinr_cosp.atan2(cosr_cosp);

    let sinp = 2.0 * (w * y - z * x);
    let pitch = if sinp.abs() >= 1.0 {
        (PI / 2.0).copysign(sinp)
    } else {
        sinp.asin()
    };

    let siny_cosp = 2.0 * (w * z + x * y);
    let cosy_cosp = 1.0 - 2.0 * (y * y + z * z);
    let yaw = siny_cosp.atan2(cosy_cosp);

    (roll * 180.0 / PI, pitch * 180.0 / PI, yaw * 180.0 / PI)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offset(name: &str) -> WuwaOffset {
        WuwaOffset {
            name: name.to_string(),
            global_gworld: 0x100,
            uworld_persistentlevel: 0x38,
            uworld_owninggameinstance: 0x1B8,
            ulevel_lastworldorigin: 0xC8,
            ugameinstance_localplayers: 0x40,
            uplayer_playercontroller: 0x38,
            aplayercontroller_acknowlegedpawn: 0x340,
            aactor_rootcomponent: 0x1A0,
            uscenecomponent_componenttoworld: 0x1E0,
        }
    }

    fn transform() -> FTransformDouble {
        FTransformDouble {
            rot_x: 0.0,
            rot_y: 0.0,
            rot_z: 0.0,
            rot_w: 1.0,
            loc_x: 10.0,
            loc_y: 20.0,
            loc_z: 30.0,
            scale_x: 1.0,
            scale_y: 1.0,
            scale_z: 1.0,
        }
    }

    fn err() -> NativeError {
        ValueReadError {
            message: "read failed".into(),
        }
    }

    #[test]
    fn classify_ptr_classes() {
        assert_eq!(classify_ptr(0), "NULL");
        assert_eq!(classify_ptr(0xFFFF), "~NULL");
        assert_eq!(classify_ptr(0x0000_8000_0000_0000), "!canon");
        assert_eq!(classify_ptr(0x1_0008), "!align");
        assert_eq!(classify_ptr(0x1_0000), "ok");
    }

    #[test]
    fn quat_to_euler_identity_and_yaw() {
        assert_eq!(quat_to_euler(0.0, 0.0, 0.0, 1.0), (0.0, 0.0, 0.0));
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let (roll, pitch, yaw) = quat_to_euler(0.0, 0.0, h, h);
        assert!(roll.abs() < 1e-3 && pitch.abs() < 1e-3 && (yaw - 90.0).abs() < 1e-3);
    }

    /// Every pointer read returns address + 0x1000, so the chain is fully
    /// determined by the offsets.
    #[test]
    fn walk_pointer_chain_success_adds_world_origin() {
        let info = walk_pointer_chain(
            |a| Ok(a + 0x1000),
            |_| Ok(transform()),
            |_| Ok(FIntVector { x: 1, y: 2, z: 3 }),
            0x10_0000,
            &offset("v"),
        )
        .unwrap();
        assert_eq!((info.x, info.y, info.z), (11.0, 22.0, 33.0));
        assert_eq!((info.roll, info.pitch, info.yaw), (0.0, 0.0, 0.0));
        assert!(info.world.is_none());
    }

    #[test]
    fn walk_pointer_chain_reports_failing_link() {
        let mut n = 0;
        let e = walk_pointer_chain(
            |_| {
                n += 1;
                if n == 5 {
                    Ok(0)
                } else if n == 6 {
                    Err(err())
                } else {
                    Ok(0x2_0000)
                }
            },
            |_| Ok(transform()),
            |_| Ok(FIntVector { x: 0, y: 0, z: 0 }),
            0x10_0000,
            &offset("v"),
        )
        .unwrap_err();
        match e {
            PointerChainError { message } => {
                assert!(
                    message.starts_with("chain['RootComponent' 0+1A0 NULL]"),
                    "{message}"
                );
            }
            other => panic!("{other}"),
        }
    }

    #[test]
    fn select_and_walk_caches_the_working_offset() {
        let offsets = [offset("bad"), offset("good")];
        let mut cached = None;
        let info = select_and_walk(
            &mut cached,
            &offsets,
            |o| {
                if o.name == "good" {
                    Ok(0x10_0000)
                } else {
                    Err(err())
                }
            },
            |a| Ok(a + 0x1000),
            |_| Ok(transform()),
            |_| Ok(FIntVector { x: 0, y: 0, z: 0 }),
        )
        .unwrap();
        assert_eq!(info.x, 10.0);
        assert_eq!(cached.map(|o| o.name), Some("good".to_string()));
    }

    #[test]
    fn select_and_walk_returns_first_error_or_fallback() {
        let mut cached = None;
        let e = select_and_walk(
            &mut cached,
            &[offset("a")],
            |_| Err(err()),
            |a| Ok(a),
            |_| Ok(transform()),
            |_| Ok(FIntVector { x: 0, y: 0, z: 0 }),
        )
        .unwrap_err();
        assert!(matches!(e, ValueReadError { .. }));
        let e = select_and_walk(
            &mut cached,
            &[],
            |_| Err(err()),
            |a| Ok(a),
            |_| Ok(transform()),
            |_| Ok(FIntVector { x: 0, y: 0, z: 0 }),
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "사용 가능한 버전 값을 찾지 못했습니다.");
    }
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
