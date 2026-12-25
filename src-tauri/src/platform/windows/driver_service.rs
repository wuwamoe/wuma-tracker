//! Starts/stops the WumaDisplayService kernel driver via the Service Control
//! Manager, tied to this app's own lifecycle (see `lib.rs`'s setup and
//! post-`run_return` cleanup) instead of relying on the driver staying
//! started indefinitely after the installer's one-time `sc start`.
//!
//! The service is registered `start= demand` (see
//! `driver/scripts/register-driver.ps1`, which the installer runs),
//! not `start= auto` — nothing else re-starts it after a reboot, so without
//! this the driver would simply be unavailable (registered but not running)
//! until something calls `sc start` again. This keeps the driver loaded only
//! while the app that uses it is actually running, matching this project's
//! "only active when actually needed" design
//! (see `driver/docs/DIRECT-ACCESS-PLAN.md`) rather than switching the
//! service to auto-start and leaving it loaded whether or not the app ever
//! runs on a given boot.
//!
//! Both operations are best-effort: a failure here is logged, not propagated
//! as a hard error, because the coordinate-read path
//! (`driver_client.rs::call_driver_get_location`) already reports
//! `DriverUnavailable` on its own if the device still can't be opened
//! afterward — there is no separate user-facing state this module needs to
//! own.

use std::io::Error;
use std::ptr::null_mut;

use winapi::um::winsvc::{
    ControlService, QueryServiceStatus, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP,
    StartServiceW,
};

use super::scm::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_NOT_ACTIVE, SERVICE_NAME, Scm, last_error,
};

/// Starts the driver service if it isn't already running.
pub fn ensure_running() {
    let scm = match Scm::open(SC_MANAGER_CONNECT) {
        Ok(scm) => scm,
        Err(code) => {
            log::warn!(
                "드라이버 서비스 관리자 연결 실패: {}",
                Error::from_raw_os_error(code)
            );
            return;
        }
    };
    let svc = match scm.service(SERVICE_NAME, SERVICE_START | SERVICE_QUERY_STATUS) {
        Ok(svc) => svc,
        Err(code) => {
            log::warn!(
                "드라이버 서비스를 열지 못했습니다 (설치 확인 필요): {}",
                Error::from_raw_os_error(code)
            );
            return;
        }
    };

    unsafe {
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        if QueryServiceStatus(svc.0, &mut status) != 0 && status.dwCurrentState == SERVICE_RUNNING {
            return;
        }

        if StartServiceW(svc.0, 0, null_mut()) == 0 {
            let code = last_error();
            if code != ERROR_SERVICE_ALREADY_RUNNING {
                log::warn!(
                    "드라이버 서비스 시작 실패: {}",
                    Error::from_raw_os_error(code)
                );
            }
        } else {
            log::info!("드라이버 서비스 시작됨");
        }
    }
}

/// Stops the driver service.
pub fn stop() {
    let Ok(scm) = Scm::open(SC_MANAGER_CONNECT) else {
        return;
    };
    let Ok(svc) = scm.service(SERVICE_NAME, SERVICE_STOP | SERVICE_QUERY_STATUS) else {
        return;
    };

    unsafe {
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        if ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status) == 0 {
            let code = last_error();
            if code != ERROR_SERVICE_NOT_ACTIVE {
                log::warn!(
                    "드라이버 서비스 정지 실패: {}",
                    Error::from_raw_os_error(code)
                );
            }
        } else {
            log::info!("드라이버 서비스 정지됨");
        }
    }
}
