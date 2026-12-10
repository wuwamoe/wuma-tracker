//! Per-OS process backends and OS services.

#[cfg(any(target_os = "macos", test))]
pub mod macos;
#[cfg(windows)]
pub mod windows;

#[cfg(target_os = "macos")]
pub use self::macos::proc::MacProc as PlatformProc;
#[cfg(windows)]
pub use self::windows::driver_client::WinProcDriver as PlatformProc;
