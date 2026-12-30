//! Event names the frontend listens to.

use tauri::{AppHandle, Emitter};

pub const EVENT_LOCATION_CHANGE: &str = "handle-location-change";
pub const EVENT_TRACKER_ERROR: &str = "handle-tracker-error";
pub const EVENT_ERROR_TOAST: &str = "report-error-toast";
pub const EVENT_GLOBAL_STATE_CHANGE: &str = "handle-global-state-change";
#[cfg(target_os = "macos")]
pub const EVENT_HOTKEY_STATUS: &str = "handle-hotkey-status";

/// Shows `message` as an error toast in the frontend.
pub fn report_error_toast(app_handle: &AppHandle, message: String) {
    if let Err(emit_err) = app_handle.emit(EVENT_ERROR_TOAST, message) {
        log::error!("Failed to emit error to frontend: {}", emit_err);
    }
}
