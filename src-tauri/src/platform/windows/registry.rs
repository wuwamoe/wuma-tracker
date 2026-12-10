//! Registry reads for the doctor: service key names, HVCI, Windows build.

use std::ptr::null_mut;

use winapi::shared::minwindef::{DWORD, HKEY};
use winapi::shared::winerror::ERROR_SUCCESS;
use winapi::um::winnt::{KEY_READ, REG_DWORD, REG_SZ};
use winapi::um::winreg::{
    HKEY_LOCAL_MACHINE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};

use super::scm::wide;

pub(super) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

pub(super) fn open_key(path: &str) -> Option<Key> {
    let path_w = wide(path);
    let mut key: HKEY = null_mut();
    let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path_w.as_ptr(), 0, KEY_READ, &mut key) };
    (rc == ERROR_SUCCESS as i32).then_some(Key(key))
}

pub(super) fn service_key_names() -> Vec<String> {
    let Some(key) = open_key(r"SYSTEM\CurrentControlSet\Services") else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut buf = [0u16; 256];
    for i in 0.. {
        let mut len = buf.len() as DWORD;
        let rc = unsafe {
            RegEnumKeyExW(
                key.0,
                i,
                buf.as_mut_ptr(),
                &mut len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if rc != ERROR_SUCCESS as i32 {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    names
}

pub(super) fn reg_dword(path: &str, value: &str) -> Option<u32> {
    let key = open_key(path)?;
    let value_w = wide(value);
    let mut ty: DWORD = 0;
    let mut data: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as DWORD;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            value_w.as_ptr(),
            null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut len,
        )
    };
    (rc == ERROR_SUCCESS as i32 && ty == REG_DWORD).then_some(data)
}

pub(super) fn reg_string(path: &str, value: &str) -> Option<String> {
    let key = open_key(path)?;
    let value_w = wide(value);
    let mut ty: DWORD = 0;
    let mut buf = [0u16; 128];
    let mut len = (buf.len() * 2) as DWORD;
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            value_w.as_ptr(),
            null_mut(),
            &mut ty,
            buf.as_mut_ptr() as *mut u8,
            &mut len,
        )
    };
    if rc != ERROR_SUCCESS as i32 || ty != REG_SZ {
        return None;
    }
    let chars = (len as usize / 2).min(buf.len());
    Some(
        String::from_utf16_lossy(&buf[..chars])
            .trim_end_matches('\0')
            .to_string(),
    )
}

pub(super) fn windows_build() -> String {
    const CV: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    match (reg_string(CV, "CurrentBuild"), reg_dword(CV, "UBR")) {
        (Some(build), Some(ubr)) => format!("{}.{}", build, ubr),
        (Some(build), None) => build,
        _ => "알 수 없음".to_string(),
    }
}
