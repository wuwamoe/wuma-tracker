//! What the frontend sees as app state: `GlobalState`, kept in a watch
//! channel inside Tauri's managed `TauriState`, and the task that emits every
//! change to the webview.

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::supervisor::SupervisorHandle;

pub(crate) struct TauriState {
    pub(crate) supervisor: SupervisorHandle,
    pub(crate) global_state: watch::Sender<GlobalState>,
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

// GlobalState.proc_state / server_state values (numbers on the wire).
pub const PROC_DETACHED: i32 = 0;
pub const PROC_ATTACHED: i32 = 1;
pub const SERVER_DOWN: i32 = 0;
pub const SERVER_LISTENING: i32 = 1;

pub fn get_global_state(app_handle: &AppHandle) -> GlobalState {
    app_handle
        .state::<TauriState>()
        .global_state
        .borrow()
        .clone()
}

pub fn set_global_state(app_handle: &AppHandle, value: GlobalState) {
    let _ = app_handle.state::<TauriState>().global_state.send(value);
}

pub fn mutate_global_state(app_handle: &AppHandle, f: impl FnOnce(&mut GlobalState)) {
    app_handle.state::<TauriState>().global_state.send_modify(f);
}

/// A clone of the `GlobalState` sender for code that has no `AppHandle`
/// (the signaling transports, and tests).
#[derive(Clone)]
pub struct StateHandle(watch::Sender<GlobalState>);

impl StateHandle {
    #[cfg(test)]
    pub fn new(tx: watch::Sender<GlobalState>) -> Self {
        Self(tx)
    }

    pub fn from_app(app_handle: &AppHandle) -> Self {
        Self(app_handle.state::<TauriState>().global_state.clone())
    }

    /// Same as `mutate_global_state`: one notification per call.
    pub fn mutate(&self, f: impl FnOnce(&mut GlobalState)) {
        self.0.send_modify(f);
    }
}

/// Emits every `GlobalState` change to the frontend.
pub fn spawn_state_emitter(app: &AppHandle) {
    let mut state_rx = app.state::<TauriState>().global_state.subscribe();
    let emit_handle = app.clone();
    tokio::spawn(async move {
        while state_rx.changed().await.is_ok() {
            let state = state_rx.borrow_and_update().clone();
            let _ = emit_handle.emit(crate::events::EVENT_GLOBAL_STATE_CHANGE, state);
        }
    });
}
