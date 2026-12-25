//! Service Control Manager helpers shared by the doctor and the driver
//! service: RAII handles, the service and driver file names, Win32 codes.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use winapi::shared::minwindef::DWORD;
use winapi::shared::winerror::ERROR_INSUFFICIENT_BUFFER;
use winapi::um::winnt::{
    DELETE, SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, SERVICE_KERNEL_DRIVER,
};
use winapi::um::winsvc::{
    CloseServiceHandle, ControlService, CreateServiceW, DeleteService, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatus, SC_HANDLE,
    SERVICE_CONTROL_STOP, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, StartServiceW,
};

pub(super) const SERVICE_NAME: &str = "WumaDisplayService";
pub(super) const SYS_NAME: &str = "WumaDisplayService.sys";

pub(super) const ERROR_ACCESS_DENIED: i32 = 5;
pub(super) const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
pub(super) const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
pub(super) const ERROR_SERVICE_MARKED_FOR_DELETE: i32 = 1072;
pub(super) const ERROR_INVALID_IMAGE_HASH: i32 = 577;
pub(super) const ERROR_DRIVER_BLOCKED: i32 = 1275;
pub(super) const ERROR_SERVICE_NOT_ACTIVE: i32 = 1062;

pub(super) fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(super) fn last_error() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub(super) struct Scm(SC_HANDLE);

pub(super) struct Svc(pub(super) SC_HANDLE);

impl Drop for Scm {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

impl Drop for Svc {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

impl Scm {
    pub(super) fn open(access: DWORD) -> Result<Self, i32> {
        let h = unsafe { OpenSCManagerW(null_mut(), null_mut(), access) };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Scm(h))
        }
    }

    pub(super) fn service(&self, name: &str, access: DWORD) -> Result<Svc, i32> {
        let name_w = wide(name);
        let h = unsafe { OpenServiceW(self.0, name_w.as_ptr(), access) };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Svc(h))
        }
    }

    /// (ImagePath, start type)
    pub(super) fn query_config(&self) -> Result<(String, DWORD), i32> {
        let svc = self.service(SERVICE_NAME, SERVICE_QUERY_CONFIG)?;
        unsafe {
            let mut needed: DWORD = 0;
            if QueryServiceConfigW(svc.0, null_mut(), 0, &mut needed) == 0
                && last_error() != ERROR_INSUFFICIENT_BUFFER as i32
            {
                return Err(last_error());
            }
            // QUERY_SERVICE_CONFIGW는 포인터를 담고 있으므로 8바이트 정렬 버퍼를 쓴다.
            let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
            let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            if QueryServiceConfigW(svc.0, cfg, (buf.len() * 8) as DWORD, &mut needed) == 0 {
                return Err(last_error());
            }
            let image = wide_ptr_to_string((*cfg).lpBinaryPathName);
            Ok((image, (*cfg).dwStartType))
        }
    }

    pub(super) fn state(&self, name: &str) -> Option<DWORD> {
        let svc = self.service(name, SERVICE_QUERY_STATUS).ok()?;
        let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { QueryServiceStatus(svc.0, &mut status) } == 0 {
            return None;
        }
        Some(status.dwCurrentState)
    }

    /// 기존 서비스가 있으면 멈추고 지운 뒤, register-driver.ps1과 같은 설정으로
    /// 새로 만든다.
    pub(super) fn recreate(&self, sys_path: &Path) -> Result<(), i32> {
        if let Ok(svc) = self.service(SERVICE_NAME, SERVICE_STOP | SERVICE_QUERY_STATUS | DELETE) {
            unsafe {
                let mut status: SERVICE_STATUS = std::mem::zeroed();
                ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status);
                for _ in 0..20 {
                    if QueryServiceStatus(svc.0, &mut status) == 0
                        || status.dwCurrentState == SERVICE_STOPPED
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                if DeleteService(svc.0) == 0 && last_error() != ERROR_SERVICE_MARKED_FOR_DELETE {
                    return Err(last_error());
                }
            }
        }

        let name_w = wide(SERVICE_NAME);
        let path_w = wide(&sys_path.to_string_lossy());
        // 삭제 직후엔 핸들이 다 닫힐 때까지 1072(삭제 대기 중)가 날 수 있다.
        for _ in 0..20 {
            let h = unsafe {
                CreateServiceW(
                    self.0,
                    name_w.as_ptr(),
                    name_w.as_ptr(),
                    SERVICE_START | SERVICE_QUERY_STATUS,
                    SERVICE_KERNEL_DRIVER,
                    SERVICE_DEMAND_START,
                    SERVICE_ERROR_NORMAL,
                    path_w.as_ptr(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if !h.is_null() {
                drop(Svc(h));
                return Ok(());
            }
            let code = last_error();
            if code != ERROR_SERVICE_MARKED_FOR_DELETE {
                return Err(code);
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Err(ERROR_SERVICE_MARKED_FOR_DELETE)
    }

    /// `Ok(true)` = 이번에 시작함, `Ok(false)` = 이미 실행 중.
    pub(super) fn start(&self) -> Result<bool, i32> {
        if self.state(SERVICE_NAME) == Some(SERVICE_RUNNING) {
            return Ok(false);
        }
        let svc = self.service(SERVICE_NAME, SERVICE_START)?;
        if unsafe { StartServiceW(svc.0, 0, null_mut()) } != 0 {
            return Ok(true);
        }
        match last_error() {
            ERROR_SERVICE_ALREADY_RUNNING => Ok(false),
            code => Err(code),
        }
    }
}

pub(super) unsafe fn wide_ptr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}
