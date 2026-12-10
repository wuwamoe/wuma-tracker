//! 드라이버 진단 ("드라이버 진단" 버튼). specs/0014-tracker-driver-doctor.md 참고.
//!
//! 드라이버 파일 → 서비스 등록 → 서비스 시작 → 디바이스 열기 순서로 확인하고,
//! 안전하게 고칠 수 있는 것(서비스 미등록/경로 불일치/비활성화, 미시작)은 직접
//! 고친다. 앱이 이미 관리자 권한(admin.manifest)이므로 PowerShell 없이 SCM을
//! 직접 호출한다. 고치지 못하면 원인 추정 메시지와, 지원 글에 붙여넣을 수 있는
//! 텍스트 리포트를 돌려준다.
//!
//! 리포트에는 로그, IP, 방 코드, 사용자 경로를 넣지 않는다 — 공개 게시판에
//! 그대로 붙여넣는 용도다.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use winapi::shared::minwindef::{DWORD, HKEY};
use winapi::shared::winerror::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use winapi::um::winnt::{
    DELETE, KEY_READ, REG_DWORD, REG_SZ, SERVICE_DEMAND_START, SERVICE_DISABLED,
    SERVICE_ERROR_NORMAL, SERVICE_KERNEL_DRIVER,
};
use winapi::um::winreg::{
    HKEY_LOCAL_MACHINE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use winapi::um::winsvc::{
    CloseServiceHandle, ControlService, CreateServiceW, DeleteService, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatus, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_CONTROL_STOP, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP,
    SERVICE_STOPPED, StartServiceW,
};

const SERVICE_NAME: &str = "WumaDisplayService";
const SYS_NAME: &str = "WumaDisplayService.sys";

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
const ERROR_SERVICE_MARKED_FOR_DELETE: i32 = 1072;
const ERROR_INVALID_IMAGE_HASH: i32 = 577;
const ERROR_DRIVER_BLOCKED: i32 = 1275;

/// 드라이버 로드를 막은 사례가 있는(또는 같은 방식으로 막을 수 있는) 커널 구성요소.
/// (표시 이름, 서비스 키 이름 접두사)
/// Riot Vanguard는 넣지 않는다: 같이 써도 문제없는 것이 확인됐다 (WUMA-61).
const KNOWN_BLOCKERS: &[(&str, &str)] = &[
    ("FACEIT Anti-Cheat", "FACEIT"),
    ("360 Total Security", "360"),
    ("360 Total Security", "BAPIDRV"),
];

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorStep {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    /// 드라이버를 지금 쓸 수 있는 상태인가.
    pub ok: bool,
    /// 사용자에게 보여줄 결론 한두 문장.
    pub verdict: String,
    pub steps: Vec<DoctorStep>,
    /// 진단이 직접 고친 것들.
    pub fixed: Vec<String>,
    /// 지원 글에 붙여넣을 텍스트.
    pub report_text: String,
}

struct Blocker {
    label: &'static str,
    service: String,
    running: bool,
}

pub fn run(app_version: &str) -> DoctorReport {
    let mut steps = Vec::new();
    let mut fixed = Vec::new();

    let blockers = find_blockers();
    let sys_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(SYS_NAME)));

    let verdict = diagnose(sys_path.as_deref(), &blockers, &mut steps, &mut fixed);
    let ok = verdict.is_none();
    let verdict = verdict.unwrap_or_else(|| "드라이버가 정상 동작 중입니다.".to_string());

    let report_text = render_report(app_version, ok, &verdict, &steps, &fixed, &blockers);
    log::info!("드라이버 진단 결과:\n{}", report_text);

    DoctorReport {
        ok,
        verdict,
        steps,
        fixed,
        report_text,
    }
}

/// 실패 시 결론 메시지를, 모두 통과하면 `None`을 돌려준다.
fn diagnose(
    sys_path: Option<&Path>,
    blockers: &[Blocker],
    steps: &mut Vec<DoctorStep>,
    fixed: &mut Vec<String>,
) -> Option<String> {
    // 1. 드라이버 파일
    let Some(sys_path) = sys_path.filter(|p| p.is_file()) else {
        steps.push(step(
            "드라이버 파일",
            false,
            "설치 폴더에 WumaDisplayService.sys가 없음",
        ));
        return Some(
            "드라이버 파일이 없습니다. 백신이 격리했을 수 있습니다. \
             백신 격리함(Windows 보안 → 보호 기록)을 확인하고 트래커를 다시 설치해 주세요."
                .to_string(),
        );
    };
    let size = std::fs::metadata(sys_path).map(|m| m.len()).unwrap_or(0);
    steps.push(step(
        "드라이버 파일",
        true,
        &format!("있음 ({} bytes)", size),
    ));

    let scm = Scm::open(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)
        .or_else(|_| Scm::open(SC_MANAGER_CONNECT));
    let scm = match scm {
        Ok(scm) => scm,
        Err(code) => {
            steps.push(step(
                "서비스 관리자",
                false,
                &format!("열기 실패 (오류 {})", code),
            ));
            return Some(format!(
                "Windows 서비스 관리자에 접근하지 못했습니다 (오류 {}). \
                 트래커를 관리자 권한으로 실행했는지 확인해 주세요.",
                code
            ));
        }
    };

    // 2. 서비스 등록
    let expected = normalize_image_path(&sys_path.to_string_lossy());
    match scm.query_config() {
        Ok((image_path, start_type)) => {
            let path_ok = normalize_image_path(&image_path) == expected;
            let enabled = start_type != SERVICE_DISABLED;
            if path_ok && enabled {
                steps.push(step("서비스 등록", true, "정상"));
            } else {
                let why = if !path_ok {
                    "경로 불일치"
                } else {
                    "비활성화됨"
                };
                match scm.recreate(sys_path) {
                    Ok(()) => {
                        steps.push(step("서비스 등록", true, &format!("{} → 다시 등록함", why)));
                        fixed.push(format!("드라이버 서비스 다시 등록 ({})", why));
                    }
                    Err(code) => {
                        steps.push(step(
                            "서비스 등록",
                            false,
                            &format!("{}, 다시 등록 실패 (오류 {})", why, code),
                        ));
                        return Some(format!(
                            "드라이버 서비스를 다시 등록하지 못했습니다 (오류 {}). \
                             재부팅 후 다시 진단해 주세요.",
                            code
                        ));
                    }
                }
            }
        }
        Err(ERROR_SERVICE_DOES_NOT_EXIST) => match scm.recreate(sys_path) {
            Ok(()) => {
                steps.push(step("서비스 등록", true, "없음 → 새로 등록함"));
                fixed.push("드라이버 서비스 새로 등록".to_string());
            }
            Err(code) => {
                steps.push(step(
                    "서비스 등록",
                    false,
                    &format!("없음, 등록 실패 (오류 {})", code),
                ));
                return Some(format!(
                    "드라이버 서비스를 등록하지 못했습니다 (오류 {}). 트래커를 다시 설치해 주세요.",
                    code
                ));
            }
        },
        Err(code) => {
            steps.push(step(
                "서비스 등록",
                false,
                &format!("조회 실패 (오류 {})", code),
            ));
            return Some(format!(
                "드라이버 서비스 정보를 읽지 못했습니다 (오류 {}).",
                code
            ));
        }
    }

    // 3. 서비스 시작
    match scm.start() {
        Ok(started) => {
            if started {
                fixed.push("드라이버 서비스 시작".to_string());
            }
            steps.push(step(
                "서비스 시작",
                true,
                if started {
                    "멈춰 있었음 → 시작함"
                } else {
                    "실행 중"
                },
            ));
        }
        Err(code) => {
            steps.push(step(
                "서비스 시작",
                false,
                &format!("시작 실패 (오류 {})", code),
            ));
            return Some(start_failure_verdict(code, blockers));
        }
    }

    // 4. 디바이스 열기. 트래커 자신의 폴링이 잠깐 핸들을 쥐고 있을 수 있어
    // 한 번 더 시도한다.
    let mut probe = crate::platform::windows::driver_client::probe_device();
    if probe == Err(ERROR_ACCESS_DENIED) {
        std::thread::sleep(std::time::Duration::from_millis(300));
        probe = crate::platform::windows::driver_client::probe_device();
    }
    match probe {
        Ok(()) => {
            steps.push(step("드라이버 연결", true, "정상"));
            None
        }
        Err(ERROR_ACCESS_DENIED) => {
            steps.push(step(
                "드라이버 연결",
                false,
                "다른 프로그램이 사용 중 (오류 5)",
            ));
            Some(
                "드라이버는 실행 중이지만 다른 프로그램이 이미 연결해 있습니다. \
                 트래커가 두 개 이상 켜져 있지 않은지 작업 관리자에서 확인해 주세요."
                    .to_string(),
            )
        }
        Err(code) => {
            steps.push(step(
                "드라이버 연결",
                false,
                &format!("열기 실패 (오류 {})", code),
            ));
            Some(format!(
                "드라이버는 실행 중이지만 연결하지 못했습니다 (오류 {}). 진단 정보를 복사해 문의해 주세요.",
                code
            ))
        }
    }
}

fn start_failure_verdict(code: i32, blockers: &[Blocker]) -> String {
    // 설치만 돼 있고 멈춰 있는 구성요소는 로드를 막을 수 없으므로 실행 중인 것만 탓한다.
    let running: Vec<&str> = blockers
        .iter()
        .filter(|b| b.running)
        .map(|b| b.label)
        .collect();

    if code == ERROR_ACCESS_DENIED {
        return "드라이버를 시작할 권한이 없습니다 (오류 5). 트래커를 관리자 권한으로 실행해 주세요."
            .to_string();
    }
    if code == ERROR_INVALID_IMAGE_HASH || code == ERROR_DRIVER_BLOCKED {
        return format!(
            "Windows가 드라이버 로드를 막았습니다 (오류 {}). 메모리 무결성이나 \
             취약한 드라이버 차단 목록 설정을 확인해 주세요.",
            code
        );
    }
    if let Some(name) = running.first() {
        return format!(
            "{}이(가) 드라이버 로드를 막고 있는 것으로 보입니다 (오류 {}). \
             해당 프로그램을 종료하거나 제거한 뒤 PC를 재부팅하고 다시 진단해 주세요.",
            name, code
        );
    }
    format!(
        "드라이버를 시작하지 못했습니다 (오류 {}). 다른 보안 프로그램이나 안티치트가 \
         막고 있을 수 있습니다. PC를 재부팅한 뒤 게임을 켜기 전에 다시 진단해 보고, \
         그래도 안 되면 진단 정보를 복사해 문의해 주세요.",
        code
    )
}

fn render_report(
    app_version: &str,
    ok: bool,
    verdict: &str,
    steps: &[DoctorStep],
    fixed: &[String],
    blockers: &[Blocker],
) -> String {
    let mut out = String::new();
    out.push_str("[명조 맵스 트래커 드라이버 진단]\n");
    out.push_str(&format!("앱 버전: {}\n", app_version));
    out.push_str(&format!("Windows 빌드: {}\n", windows_build()));
    out.push_str(&format!(
        "메모리 무결성(HVCI): {}\n",
        match reg_dword(
            r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity",
            "Enabled",
        ) {
            Some(1) => "켜짐",
            Some(_) => "꺼짐",
            None => "알 수 없음",
        }
    ));
    out.push_str(&format!("결과: {}\n", if ok { "정상" } else { "실패" }));
    out.push_str(&format!("결론: {}\n", verdict));
    out.push_str("\n단계:\n");
    for s in steps {
        out.push_str(&format!(
            "- [{}] {}: {}\n",
            if s.ok { "OK" } else { "실패" },
            s.name,
            s.detail
        ));
    }
    if !fixed.is_empty() {
        out.push_str("\n자동 조치:\n");
        for f in fixed {
            out.push_str(&format!("- {}\n", f));
        }
    }
    out.push_str("\n충돌 가능 프로그램:\n");
    if blockers.is_empty() {
        out.push_str("- 없음\n");
    } else {
        for b in blockers {
            out.push_str(&format!(
                "- {} ({}): {}\n",
                b.label,
                b.service,
                if b.running { "실행 중" } else { "설치됨" }
            ));
        }
    }
    out
}

fn step(name: &str, ok: bool, detail: &str) -> DoctorStep {
    DoctorStep {
        name: name.to_string(),
        ok,
        detail: detail.to_string(),
    }
}

/// `\??\C:\...`, `\\?\C:\...`, 대소문자 차이를 무시하고 비교하기 위한 정규화.
fn normalize_image_path(p: &str) -> String {
    let p = p.trim().trim_matches('"');
    let p = p
        .strip_prefix(r"\??\")
        .or_else(|| p.strip_prefix(r"\\?\"))
        .unwrap_or(p);
    p.to_lowercase()
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn last_error() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

// --- SCM ---------------------------------------------------------------

struct Scm(SC_HANDLE);

struct Svc(SC_HANDLE);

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
    fn open(access: DWORD) -> Result<Self, i32> {
        let h = unsafe { OpenSCManagerW(null_mut(), null_mut(), access) };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Scm(h))
        }
    }

    fn service(&self, name: &str, access: DWORD) -> Result<Svc, i32> {
        let name_w = wide(name);
        let h = unsafe { OpenServiceW(self.0, name_w.as_ptr(), access) };
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Svc(h))
        }
    }

    /// (ImagePath, start type)
    fn query_config(&self) -> Result<(String, DWORD), i32> {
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

    fn state(&self, name: &str) -> Option<DWORD> {
        let svc = self.service(name, SERVICE_QUERY_STATUS).ok()?;
        let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { QueryServiceStatus(svc.0, &mut status) } == 0 {
            return None;
        }
        Some(status.dwCurrentState)
    }

    /// 기존 서비스가 있으면 멈추고 지운 뒤, register-driver.ps1과 같은 설정으로
    /// 새로 만든다.
    fn recreate(&self, sys_path: &Path) -> Result<(), i32> {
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
    fn start(&self) -> Result<bool, i32> {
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

fn find_blockers() -> Vec<Blocker> {
    let names = service_key_names();
    let scm = Scm::open(SC_MANAGER_CONNECT).ok();
    let mut found = Vec::new();
    for (label, prefix) in KNOWN_BLOCKERS {
        let prefix_lc = prefix.to_lowercase();
        for name in names
            .iter()
            .filter(|n| n.to_lowercase().starts_with(&prefix_lc))
        {
            let running = scm
                .as_ref()
                .and_then(|s| s.state(name))
                .is_some_and(|st| st == SERVICE_RUNNING);
            found.push(Blocker {
                label,
                service: name.clone(),
                running,
            });
        }
    }
    found
}

// --- registry ----------------------------------------------------------

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn open_key(path: &str) -> Option<Key> {
    let path_w = wide(path);
    let mut key: HKEY = null_mut();
    let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path_w.as_ptr(), 0, KEY_READ, &mut key) };
    (rc == ERROR_SUCCESS as i32).then_some(Key(key))
}

fn service_key_names() -> Vec<String> {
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

fn reg_dword(path: &str, value: &str) -> Option<u32> {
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

fn reg_string(path: &str, value: &str) -> Option<String> {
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

fn windows_build() -> String {
    const CV: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    match (reg_string(CV, "CurrentBuild"), reg_dword(CV, "UBR")) {
        (Some(build), Some(ubr)) => format!("{}.{}", build, ubr),
        (Some(build), None) => build,
        _ => "알 수 없음".to_string(),
    }
}

unsafe fn wide_ptr_to_string(p: *const u16) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker(label: &'static str, running: bool) -> Blocker {
        Blocker {
            label,
            service: "svc".into(),
            running,
        }
    }

    #[test]
    fn normalize_image_path_forms() {
        let want = r"c:\program files\wumatracker\wumadisplayservice.sys";
        for p in [
            r"\??\C:\Program Files\WumaTracker\WumaDisplayService.sys",
            r"\\?\C:\Program Files\WumaTracker\WumaDisplayService.sys",
            r#""C:\Program Files\WumaTracker\WumaDisplayService.sys""#,
            r"  C:\PROGRAM FILES\WumaTracker\WumaDisplayService.sys ",
        ] {
            assert_eq!(normalize_image_path(p), want, "{p}");
        }
    }

    #[test]
    fn start_failure_verdicts() {
        assert!(
            start_failure_verdict(5, &[blocker("X", true)])
                .starts_with("드라이버를 시작할 권한이 없습니다 (오류 5)")
        );
        assert!(
            start_failure_verdict(577, &[])
                .starts_with("Windows가 드라이버 로드를 막았습니다 (오류 577)")
        );
        assert!(
            start_failure_verdict(1275, &[])
                .starts_with("Windows가 드라이버 로드를 막았습니다 (오류 1275)")
        );
        assert!(
            start_failure_verdict(2, &[blocker("360 Total Security", true)]).starts_with(
                "360 Total Security이(가) 드라이버 로드를 막고 있는 것으로 보입니다 (오류 2)"
            )
        );
        // Installed but stopped is not blamed.
        assert!(
            start_failure_verdict(2, &[blocker("360 Total Security", false)])
                .starts_with("드라이버를 시작하지 못했습니다 (오류 2)")
        );
    }

    /// The Windows build and HVCI lines read the live registry, so they are
    /// masked.
    #[test]
    fn render_report_snapshot() {
        let steps = vec![
            step("드라이버 파일", true, "있음 (1 bytes)"),
            step("서비스 시작", false, "시작 실패 (오류 2)"),
        ];
        let fixed = vec!["드라이버 서비스 새로 등록".to_string()];
        let text = render_report(
            "9.9.9",
            false,
            "결론 문장",
            &steps,
            &fixed,
            &[blocker("FACEIT Anti-Cheat", false)],
        );
        let masked: Vec<String> = text
            .lines()
            .map(|l| {
                if l.starts_with("Windows 빌드:") || l.starts_with("메모리 무결성(HVCI):") {
                    l.split(':').next().unwrap().to_string() + ": *"
                } else {
                    l.to_string()
                }
            })
            .collect();
        assert_eq!(
            masked.join("\n"),
            "[명조 맵스 트래커 드라이버 진단]\n앱 버전: 9.9.9\nWindows 빌드: *\n메모리 무결성(HVCI): *\n결과: 실패\n결론: 결론 문장\n\n단계:\n- [OK] 드라이버 파일: 있음 (1 bytes)\n- [실패] 서비스 시작: 시작 실패 (오류 2)\n\n자동 조치:\n- 드라이버 서비스 새로 등록\n\n충돌 가능 프로그램:\n- FACEIT Anti-Cheat (svc): 설치됨"
        );
    }
}
