use tauri::{AppHandle, Manager};

use crate::{TauriState, types::GlobalState};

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
