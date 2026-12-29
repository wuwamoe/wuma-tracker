//! macOS global hotkeys ("check nearest pin" / "view nearest pin description").
//!
//! Uses Carbon HIToolbox `RegisterEventHotKey` + `InstallEventHandler` on the
//! application event target so global shortcuts work without Input Monitoring
//! or Accessibility permissions (which break across ad-hoc re-signs).
//!
//! # Dynamic registration lifecycle
//!
//! Because Carbon `RegisterEventHotKey` intercepts registered keys at the
//! WindowServer level (preventing them from reaching the frontmost app), we
//! never keep hotkeys registered while the game is detached or unfocused:
//! - Subscribes to `NSWorkspaceDidActivateApplicationNotification` and
//!   `NSWorkspaceDidDeactivateApplicationNotification` on the main thread.
//! - Registers hotkeys only while a game process is actively attached **and**
//!   is the frontmost application (`frontmost_pid == Some(game_pid)`),
//!   including immediately at attach time if the game is already frontmost.
//! - Immediately unregisters hotkeys when focus leaves the game (including
//!   to WumaTracker's own Settings panel), when the session ends
//!   (`clear_active_session`), or when the app exits (`shutdown`).
//!
//! # Tradeoffs vs Windows (`platform/windows/hotkey.rs`)
//!
//! - **Key swallowing while in-game**: unlike Windows `GetAsyncKeyState`
//!   polling, Carbon consumes the bound key so the game does not receive it.
//!   Users are advised in Settings not to bind in-game movement/action keys.
//! - **Exact modifier matching**: Carbon `RegisterEventHotKey` requires an
//!   exact modifier bitmask match, whereas Windows permits extra held `Shift`
//!   or `Ctrl` (e.g. pressing `F9` while holding `Shift` to sprint).
//!   Registering extra modifier permutations in Carbon would swallow more key
//!   combos and increase OS shortcut conflicts; exact matching is an
//!   intentional tradeoff to avoid Accessibility / Input Monitoring
//!   permissions.
//! - **Unsupported keys**: `HIToolbox/Events.h` defines `kVK_F1`..`kVK_F20`
//!   only; `F21`..`F24` have no macOS virtual keycode and are disabled.

use crate::collector::CollectorMessage;
use crate::config::LocalStorageConfig;
use tokio::sync::mpsc;

/// Used when config.json omits `checkNearestKey` or `viewNearestKey`.
const DEFAULT_CHECK_KEY: &str = "F9";
const DEFAULT_VIEW_KEY: &str = "F10";

/// Carbon modifier masks (`HIToolbox/Events.h`).
const MOD_SHIFT: u32 = 1 << 9; // shiftKey
const MOD_OPTION: u32 = 1 << 11; // optionKey (mapped from `Alt+`)
const MOD_CONTROL: u32 = 1 << 12; // controlKey (mapped from `Ctrl+`)

/// A parsed macOS virtual keycode and Carbon modifier bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyCombo {
    keycode: u32,
    modifiers: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HotkeyAction {
    CheckNearest,
    ViewNearest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SlotSpec {
    raw: String,
    combo: Option<KeyCombo>,
    unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedHotkeys {
    check: SlotSpec,
    view: SlotSpec,
    view_conflict: bool,
}

#[derive(Clone)]
struct TrackingSession {
    game_pid: i32,
    tx: mpsc::Sender<CollectorMessage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DispatchOutcome {
    Sent,
    NotTracking,
    NotFrontmost,
    ChannelFull,
    ChannelClosed,
}

/// Parses `Ctrl+Alt+Shift+<key>`, each modifier optional, in that exact order
/// (matching `platform/windows/hotkey.rs` and `src/lib/logic/hotkey.ts`).
fn parse(hotkey: &str) -> Option<KeyCombo> {
    let mut modifiers = 0u32;
    let mut name = hotkey;
    for (prefix, bit) in [
        ("Ctrl+", MOD_CONTROL),
        ("Alt+", MOD_OPTION),
        ("Shift+", MOD_SHIFT),
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            modifiers |= bit;
            name = rest;
        }
    }
    let keycode = mac_keycode(name)?;
    Some(KeyCombo { keycode, modifiers })
}

/// Maps a key name from `src/lib/logic/hotkey-keys.json` to a macOS Carbon
/// virtual keycode (`HIToolbox/Events.h`).
fn mac_keycode(name: &str) -> Option<u32> {
    let code = match name {
        // Function keys (Events.h defines F1..F20; F21..F24 have no kVK_ code)
        "F1" => 0x7A,
        "F2" => 0x78,
        "F3" => 0x63,
        "F4" => 0x76,
        "F5" => 0x60,
        "F6" => 0x61,
        "F7" => 0x62,
        "F8" => 0x64,
        "F9" => 0x65,
        "F10" => 0x6D,
        "F11" => 0x67,
        "F12" => 0x6F,
        "F13" => 0x69,
        "F14" => 0x6B,
        "F15" => 0x71,
        "F16" => 0x6A,
        "F17" => 0x40,
        "F18" => 0x4F,
        "F19" => 0x50,
        "F20" => 0x5A,

        // ANSI letters
        "A" => 0x00,
        "S" => 0x01,
        "D" => 0x02,
        "F" => 0x03,
        "H" => 0x04,
        "G" => 0x05,
        "Z" => 0x06,
        "X" => 0x07,
        "C" => 0x08,
        "V" => 0x09,
        "B" => 0x0B,
        "Q" => 0x0C,
        "W" => 0x0D,
        "E" => 0x0E,
        "R" => 0x0F,
        "Y" => 0x10,
        "T" => 0x11,
        "O" => 0x1F,
        "U" => 0x20,
        "I" => 0x22,
        "P" => 0x23,
        "L" => 0x25,
        "J" => 0x26,
        "K" => 0x28,
        "N" => 0x2D,
        "M" => 0x2E,

        // ANSI digits
        "1" => 0x12,
        "2" => 0x13,
        "3" => 0x14,
        "4" => 0x15,
        "6" => 0x16,
        "5" => 0x17,
        "9" => 0x19,
        "7" => 0x1A,
        "8" => 0x1C,
        "0" => 0x1D,

        // Keypad
        "Num." => 0x41,
        "Num*" => 0x43,
        "Num+" => 0x45,
        "Num/" => 0x4B,
        "Num-" => 0x4E,
        "Num0" => 0x52,
        "Num1" => 0x53,
        "Num2" => 0x54,
        "Num3" => 0x55,
        "Num4" => 0x56,
        "Num5" => 0x57,
        "Num6" => 0x58,
        "Num7" => 0x59,
        "Num8" => 0x5B,
        "Num9" => 0x5C,

        // Navigation & editing
        "Up" => 0x7E,
        "Down" => 0x7D,
        "Left" => 0x7B,
        "Right" => 0x7C,
        "Insert" => 0x72, // kVK_Help (PC Insert key on macOS)
        "Delete" => 0x75, // kVK_ForwardDelete
        "Home" => 0x73,
        "End" => 0x77,
        "PageUp" => 0x74,
        "PageDown" => 0x79,
        "Space" => 0x31,
        "Tab" => 0x30,
        "Enter" => 0x24,     // kVK_Return
        "Backspace" => 0x33, // kVK_Delete
        "CapsLock" => 0x39,

        // Punctuation
        "`" => 0x32,
        "-" => 0x1B,
        "=" => 0x18,
        "[" => 0x21,
        "]" => 0x1E,
        "\\" => 0x2A,
        ";" => 0x29,
        "'" => 0x27,
        "," => 0x2B,
        "." => 0x2F,
        "/" => 0x2C,

        _ => return None,
    };
    Some(code)
}

fn resolve_slot(value: &Option<String>, default: &str) -> SlotSpec {
    let raw = value.clone().unwrap_or_else(|| default.to_string());
    if raw.is_empty() {
        return SlotSpec {
            raw,
            combo: None,
            unknown: false,
        };
    }
    match parse(&raw) {
        Some(combo) => SlotSpec {
            raw,
            combo: Some(combo),
            unknown: false,
        },
        None => SlotSpec {
            raw,
            combo: None,
            unknown: true,
        },
    }
}

/// Resolves config values into concrete macOS key combos, applying defaults
/// (`F9` / `F10`) and duplicate-key conflict defense (`check` wins).
fn resolve_hotkeys(config: &LocalStorageConfig) -> ResolvedHotkeys {
    let check = resolve_slot(&config.check_nearest_key, DEFAULT_CHECK_KEY);
    let mut view = resolve_slot(&config.view_nearest_key, DEFAULT_VIEW_KEY);
    let mut view_conflict = false;

    if check.combo.is_some() && check.combo == view.combo {
        view.combo = None;
        view_conflict = true;
    }

    ResolvedHotkeys {
        check,
        view,
        view_conflict,
    }
}

/// Carbon hotkeys should only be registered when a game is attached AND frontmost.
fn should_register_hotkeys(session: Option<&TrackingSession>, frontmost_pid: Option<i32>) -> bool {
    session.is_some_and(|active| frontmost_pid == Some(active.game_pid))
}

/// Returns true only when every requested (`combo.is_some()`) slot acquired a
/// non-null Carbon `EventHotKeyRef`. Returning false prevents caching
/// `state.applied` so future focus switches or config saves retry registration.
fn registration_succeeded(
    resolved: &ResolvedHotkeys,
    check_registered: bool,
    view_registered: bool,
) -> bool {
    let check_ok = resolved.check.combo.is_none() || check_registered;
    let view_ok = resolved.view.combo.is_none() || view_registered;
    check_ok && view_ok
}

fn dispatch_hotkey(
    action: HotkeyAction,
    session: Option<&TrackingSession>,
    frontmost_pid: Option<i32>,
) -> DispatchOutcome {
    let Some(session) = session else {
        return DispatchOutcome::NotTracking;
    };
    if frontmost_pid != Some(session.game_pid) {
        return DispatchOutcome::NotFrontmost;
    }
    let msg = match action {
        HotkeyAction::CheckNearest => CollectorMessage::CheckNearest,
        HotkeyAction::ViewNearest => CollectorMessage::ViewNearest,
    };
    match session.tx.try_send(msg) {
        Ok(()) => DispatchOutcome::Sent,
        Err(mpsc::error::TrySendError::Full(_)) => DispatchOutcome::ChannelFull,
        Err(mpsc::error::TrySendError::Closed(_)) => DispatchOutcome::ChannelClosed,
    }
}

#[cfg(target_os = "macos")]
mod runtime {
    use super::*;
    use std::cell::RefCell;
    use std::ffi::{CStr, c_char, c_void};
    use std::ptr;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    use tauri::AppHandle;

    type OSStatus = i32;
    type OSType = u32;
    type OptionBits = u32;
    type ItemCount = usize;
    type ByteCount = usize;
    type EventTargetRef = *mut c_void;
    type EventHandlerCallRef = *mut c_void;
    type EventRef = *mut c_void;
    type EventHandlerRef = *mut c_void;
    type EventHotKeyRef = *mut c_void;
    type EventHandlerUPP =
        unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus;

    const NO_ERR: OSStatus = 0;
    const EVENT_NOT_HANDLED_ERR: OSStatus = -9874;
    const K_EVENT_CLASS_KEYBOARD: OSType = u32::from_be_bytes(*b"keyb");
    const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
    const K_EVENT_PARAM_DIRECT_OBJECT: OSType = u32::from_be_bytes(*b"----");
    const TYPE_EVENT_HOT_KEY_ID: OSType = u32::from_be_bytes(*b"hkid");

    const HOTKEY_SIGNATURE: OSType = u32::from_be_bytes(*b"WMHK");
    const HOTKEY_ID_CHECK: u32 = 1;
    const HOTKEY_ID_VIEW: u32 = 2;

    const OBSERVER_CLASS_NAME: &CStr = c"WumaTrackerWorkspaceObserver";
    const SEL_APP_ACTIVATED: &CStr = c"onWorkspaceAppActivated:";
    const SEL_APP_DEACTIVATED: &CStr = c"onWorkspaceAppDeactivated:";

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct EventTypeSpec {
        event_class: OSType,
        event_kind: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct EventHotKeyID {
        signature: OSType,
        id: u32,
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> EventTargetRef;
        fn InstallEventHandler(
            in_target: EventTargetRef,
            in_handler: EventHandlerUPP,
            in_num_types: ItemCount,
            in_list: *const EventTypeSpec,
            in_user_data: *mut c_void,
            out_ref: *mut EventHandlerRef,
        ) -> OSStatus;
        fn RemoveEventHandler(in_handler_ref: EventHandlerRef) -> OSStatus;
        fn GetEventParameter(
            in_event: EventRef,
            in_name: OSType,
            in_desired_type: OSType,
            out_actual_type: *mut OSType,
            in_buffer_size: ByteCount,
            out_actual_size: *mut ByteCount,
            out_data: *mut c_void,
        ) -> OSStatus;
        fn RegisterEventHotKey(
            in_hot_key_code: u32,
            in_hot_key_modifiers: u32,
            in_hot_key_id: EventHotKeyID,
            in_target: EventTargetRef,
            in_options: OptionBits,
            out_ref: *mut EventHotKeyRef,
        ) -> OSStatus;
        fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> OSStatus;
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSWorkspaceApplicationKey: *mut c_void;
        static NSWorkspaceDidActivateApplicationNotification: *mut c_void;
        static NSWorkspaceDidDeactivateApplicationNotification: *mut c_void;
    }

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_allocateClassPair(
            superclass: *mut c_void,
            name: *const c_char,
            extra_bytes: usize,
        ) -> *mut c_void;
        fn class_addMethod(
            cls: *mut c_void,
            name: *mut c_void,
            imp: *const c_void,
            types: *const c_char,
        ) -> i8;
        fn objc_registerClassPair(cls: *mut c_void);
        fn objc_disposeClassPair(cls: *mut c_void);
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
        fn objc_msgSend();
    }

    /// RAII wrapper around Objective-C autorelease pools so AppKit queries
    /// outside the main NSRunLoop (e.g. unit tests) never leak autoreleased objects.
    struct AutoreleasePool(*mut c_void);

    impl AutoreleasePool {
        fn new() -> Self {
            Self(unsafe { objc_autoreleasePoolPush() })
        }
    }

    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    struct ActiveSession {
        id: u64,
        session: TrackingSession,
    }

    static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
    static ACTIVE_SESSION: Mutex<Option<ActiveSession>> = Mutex::new(None);
    static DESIRED_HOTKEYS: Mutex<Option<ResolvedHotkeys>> = Mutex::new(None);

    struct CarbonState {
        handler: EventHandlerRef,
        check_ref: EventHotKeyRef,
        view_ref: EventHotKeyRef,
        applied: Option<ResolvedHotkeys>,
        workspace_observer: *mut c_void,
    }

    impl Default for CarbonState {
        fn default() -> Self {
            Self {
                handler: ptr::null_mut(),
                check_ref: ptr::null_mut(),
                view_ref: ptr::null_mut(),
                applied: None,
                workspace_observer: ptr::null_mut(),
            }
        }
    }

    // Carbon HIToolbox APIs and NSWorkspace observer state are main-thread only;
    // storing refs in a thread-local accessed exclusively from the main thread
    // keeps them safe without Send.
    thread_local! {
        static CARBON_STATE: RefCell<CarbonState> = RefCell::new(CarbonState::default());
    }

    unsafe fn shared_workspace() -> *mut c_void {
        let msg_send_0_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        let cls = unsafe { objc_getClass(c"NSWorkspace".as_ptr()) };
        if cls.is_null() {
            return ptr::null_mut();
        }
        let shared_sel = unsafe { sel_registerName(c"sharedWorkspace".as_ptr()) };
        unsafe { msg_send_0_obj(cls, shared_sel) }
    }

    /// Queries `[[NSWorkspace sharedWorkspace] frontmostApplication].processIdentifier`.
    pub(super) fn frontmost_pid() -> Option<i32> {
        let _pool = AutoreleasePool::new();
        unsafe {
            let msg_send_0_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_send_0_pid: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 =
                std::mem::transmute(objc_msgSend as *const ());

            let workspace = shared_workspace();
            if workspace.is_null() {
                return None;
            }
            let front_sel = sel_registerName(c"frontmostApplication".as_ptr());
            let app = msg_send_0_obj(workspace, front_sel);
            if app.is_null() {
                return None;
            }
            let pid_sel = sel_registerName(c"processIdentifier".as_ptr());
            let pid = msg_send_0_pid(app, pid_sel);
            (pid > 0).then_some(pid)
        }
    }

    unsafe fn notification_app_pid(notification: *mut c_void) -> Option<i32> {
        if notification.is_null() {
            return None;
        }
        let msg_send_0_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        let msg_send_1_obj: unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            *mut c_void,
        ) -> *mut c_void = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        let msg_send_0_pid: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };

        let user_info =
            unsafe { msg_send_0_obj(notification, sel_registerName(c"userInfo".as_ptr())) };
        if user_info.is_null() {
            return None;
        }
        let key = unsafe { NSWorkspaceApplicationKey };
        if key.is_null() {
            return None;
        }
        let app =
            unsafe { msg_send_1_obj(user_info, sel_registerName(c"objectForKey:".as_ptr()), key) };
        if app.is_null() {
            return None;
        }
        let pid = unsafe { msg_send_0_pid(app, sel_registerName(c"processIdentifier".as_ptr())) };
        (pid > 0).then_some(pid)
    }

    pub(super) fn record_active_session(game_pid: i32, tx: mpsc::Sender<CollectorMessage>) -> u64 {
        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = ACTIVE_SESSION.lock() {
            *guard = Some(ActiveSession {
                id,
                session: TrackingSession { game_pid, tx },
            });
        }
        id
    }

    pub(super) fn remove_active_session(session_id: u64) -> bool {
        if let Ok(mut guard) = ACTIVE_SESSION.lock()
            && guard.as_ref().is_some_and(|active| active.id == session_id)
        {
            *guard = None;
            return true;
        }
        false
    }

    pub(super) fn current_session() -> Option<TrackingSession> {
        ACTIVE_SESSION
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|active| active.session.clone()))
    }

    fn current_desired() -> Option<ResolvedHotkeys> {
        DESIRED_HOTKEYS.lock().ok().and_then(|guard| guard.clone())
    }

    unsafe extern "C" fn on_workspace_app_activated(
        _this: *mut c_void,
        _cmd: *mut c_void,
        notification: *mut c_void,
    ) {
        let _ = std::panic::catch_unwind(|| {
            let _pool = AutoreleasePool::new();
            let activated_pid = unsafe { notification_app_pid(notification) };
            reconcile_on_main_thread(activated_pid.or_else(frontmost_pid), false);
        });
    }

    unsafe extern "C" fn on_workspace_app_deactivated(
        _this: *mut c_void,
        _cmd: *mut c_void,
        notification: *mut c_void,
    ) {
        let _ = std::panic::catch_unwind(|| {
            let _pool = AutoreleasePool::new();
            let deactivated_pid = unsafe { notification_app_pid(notification) };
            if let Some(session) = current_session()
                && deactivated_pid == Some(session.game_pid)
            {
                reconcile_on_main_thread(None, false);
            }
        });
    }

    fn workspace_observer_class() -> *mut c_void {
        unsafe {
            let existing = objc_getClass(OBSERVER_CLASS_NAME.as_ptr());
            if !existing.is_null() {
                return existing;
            }
            let superclass = objc_getClass(c"NSObject".as_ptr());
            if superclass.is_null() {
                return ptr::null_mut();
            }
            let cls = objc_allocateClassPair(superclass, OBSERVER_CLASS_NAME.as_ptr(), 0);
            if cls.is_null() {
                return objc_getClass(OBSERVER_CLASS_NAME.as_ptr());
            }
            let sel_act = sel_registerName(SEL_APP_ACTIVATED.as_ptr());
            let sel_deact = sel_registerName(SEL_APP_DEACTIVATED.as_ptr());
            let ok_act = class_addMethod(
                cls,
                sel_act,
                on_workspace_app_activated as *const c_void,
                c"v@:@".as_ptr(),
            );
            let ok_deact = class_addMethod(
                cls,
                sel_deact,
                on_workspace_app_deactivated as *const c_void,
                c"v@:@".as_ptr(),
            );
            if ok_act == 0 || ok_deact == 0 {
                objc_disposeClassPair(cls);
                return ptr::null_mut();
            }
            objc_registerClassPair(cls);
            cls
        }
    }

    fn ensure_workspace_observer(state: &mut CarbonState) -> bool {
        if !state.workspace_observer.is_null() {
            return true;
        }
        let _pool = AutoreleasePool::new();
        unsafe {
            let msg_send_0_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_send_4_void: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *mut c_void,
                *mut c_void,
                *mut c_void,
                *mut c_void,
            ) = std::mem::transmute(objc_msgSend as *const ());

            let workspace = shared_workspace();
            if workspace.is_null() {
                log::warn!("Hotkey(macOS): NSWorkspace.sharedWorkspace unavailable.");
                return false;
            }
            let center =
                msg_send_0_obj(workspace, sel_registerName(c"notificationCenter".as_ptr()));
            if center.is_null() {
                log::warn!("Hotkey(macOS): NSWorkspace notificationCenter unavailable.");
                return false;
            }
            let cls = workspace_observer_class();
            if cls.is_null() {
                log::warn!("Hotkey(macOS): failed to register NSWorkspace observer class.");
                return false;
            }
            let alloc = msg_send_0_obj(cls, sel_registerName(c"alloc".as_ptr()));
            let observer = if alloc.is_null() {
                ptr::null_mut()
            } else {
                msg_send_0_obj(alloc, sel_registerName(c"init".as_ptr()))
            };
            if observer.is_null() {
                log::warn!("Hotkey(macOS): failed to allocate NSWorkspace observer.");
                return false;
            }

            let add_sel = sel_registerName(c"addObserver:selector:name:object:".as_ptr());
            msg_send_4_void(
                center,
                add_sel,
                observer,
                sel_registerName(SEL_APP_ACTIVATED.as_ptr()),
                NSWorkspaceDidActivateApplicationNotification,
                ptr::null_mut(),
            );
            msg_send_4_void(
                center,
                add_sel,
                observer,
                sel_registerName(SEL_APP_DEACTIVATED.as_ptr()),
                NSWorkspaceDidDeactivateApplicationNotification,
                ptr::null_mut(),
            );

            state.workspace_observer = observer;
            log::info!(
                "Hotkey(macOS): installed NSWorkspace activation observer (NSWorkspaceDidActivateApplicationNotification)."
            );
            true
        }
    }

    fn remove_workspace_observer(state: &mut CarbonState) {
        if state.workspace_observer.is_null() {
            return;
        }
        let _pool = AutoreleasePool::new();
        let observer = state.workspace_observer;
        state.workspace_observer = ptr::null_mut();
        unsafe {
            let msg_send_0_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_send_1_void: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_send_0_void: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const ());

            let workspace = shared_workspace();
            if !workspace.is_null() {
                let center =
                    msg_send_0_obj(workspace, sel_registerName(c"notificationCenter".as_ptr()));
                if !center.is_null() {
                    msg_send_1_void(
                        center,
                        sel_registerName(c"removeObserver:".as_ptr()),
                        observer,
                    );
                }
            }
            msg_send_0_void(observer, sel_registerName(c"release".as_ptr()));
            log::info!("Hotkey(macOS): removed NSWorkspace activation observer.");
        }
    }

    unsafe extern "C" fn carbon_hotkey_handler(
        _call_ref: EventHandlerCallRef,
        event: EventRef,
        _user_data: *mut c_void,
    ) -> OSStatus {
        let result = std::panic::catch_unwind(|| {
            let mut hk_id = EventHotKeyID::default();
            let status = unsafe {
                GetEventParameter(
                    event,
                    K_EVENT_PARAM_DIRECT_OBJECT,
                    TYPE_EVENT_HOT_KEY_ID,
                    ptr::null_mut(),
                    std::mem::size_of::<EventHotKeyID>(),
                    ptr::null_mut(),
                    (&mut hk_id as *mut EventHotKeyID).cast::<c_void>(),
                )
            };
            if status != NO_ERR || hk_id.signature != HOTKEY_SIGNATURE {
                return EVENT_NOT_HANDLED_ERR;
            }
            let action = match hk_id.id {
                HOTKEY_ID_CHECK => HotkeyAction::CheckNearest,
                HOTKEY_ID_VIEW => HotkeyAction::ViewNearest,
                _ => return EVENT_NOT_HANDLED_ERR,
            };

            let session = current_session();
            let frontmost = frontmost_pid();
            let game_pid = session.as_ref().map(|s| s.game_pid);
            match dispatch_hotkey(action, session.as_ref(), frontmost) {
                DispatchOutcome::Sent => {
                    log::info!(
                        "Hotkey(macOS): {:?} triggered (game pid={}).",
                        action,
                        game_pid.unwrap_or_default()
                    );
                }
                DispatchOutcome::NotTracking => {
                    log::debug!(
                        "Hotkey(macOS): {:?} received (ignored: game not attached).",
                        action
                    );
                }
                DispatchOutcome::NotFrontmost => {
                    log::debug!(
                        "Hotkey(macOS): {:?} received (ignored: game pid={:?} not frontmost, frontmost={:?}).",
                        action,
                        game_pid,
                        frontmost
                    );
                }
                DispatchOutcome::ChannelFull => {
                    log::warn!(
                        "Hotkey(macOS): {:?} dropped (collector channel full).",
                        action
                    );
                }
                DispatchOutcome::ChannelClosed => {
                    log::warn!(
                        "Hotkey(macOS): {:?} dropped (collector channel closed).",
                        action
                    );
                }
            }
            NO_ERR
        });

        result.unwrap_or(EVENT_NOT_HANDLED_ERR)
    }

    fn ensure_handler(state: &mut CarbonState) -> bool {
        if !state.handler.is_null() {
            return true;
        }
        let spec = EventTypeSpec {
            event_class: K_EVENT_CLASS_KEYBOARD,
            event_kind: K_EVENT_HOT_KEY_PRESSED,
        };
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                carbon_hotkey_handler,
                1,
                &spec,
                ptr::null_mut(),
                &mut state.handler,
            )
        };
        if status == NO_ERR && !state.handler.is_null() {
            log::info!("Hotkey(macOS): installed Carbon application event handler.");
            true
        } else {
            state.handler = ptr::null_mut();
            log::error!(
                "Hotkey(macOS): failed to install Carbon event handler (OSStatus={}).",
                status
            );
            false
        }
    }

    fn unregister_slot(slot_ref: &mut EventHotKeyRef, label: &str) {
        if !slot_ref.is_null() {
            let status = unsafe { UnregisterEventHotKey(*slot_ref) };
            *slot_ref = ptr::null_mut();
            if status == NO_ERR {
                log::info!("Hotkey(macOS): unregistered {}.", label);
            } else {
                log::warn!(
                    "Hotkey(macOS): UnregisterEventHotKey failed for {} (OSStatus={}).",
                    label,
                    status
                );
            }
        }
    }

    fn register_slot(
        slot: &SlotSpec,
        id: u32,
        label: &str,
        out_ref: &mut EventHotKeyRef,
        conflict: bool,
    ) {
        if conflict {
            log::warn!(
                "Hotkey(macOS): {}={:?} duplicates checkNearestKey, skipped.",
                label,
                slot.raw
            );
            return;
        }
        if slot.unknown {
            log::warn!(
                "Hotkey(macOS): unknown {} {:?}, switched off.",
                label,
                slot.raw
            );
            return;
        }
        let Some(combo) = slot.combo else {
            log::info!("Hotkey(macOS): {} disabled.", label);
            return;
        };

        let hk_id = EventHotKeyID {
            signature: HOTKEY_SIGNATURE,
            id,
        };
        let status = unsafe {
            RegisterEventHotKey(
                combo.keycode,
                combo.modifiers,
                hk_id,
                GetApplicationEventTarget(),
                0,
                out_ref,
            )
        };
        if status == NO_ERR && !out_ref.is_null() {
            log::info!(
                "Hotkey(macOS): registered {}={:?} (keycode=0x{:02X}, modifiers=0x{:X}).",
                label,
                slot.raw,
                combo.keycode,
                combo.modifiers
            );
        } else {
            *out_ref = ptr::null_mut();
            log::warn!(
                "Hotkey(macOS): failed to register {}={:?} (OSStatus={}). If macOS system shortcut conflicts, change it in Settings.",
                label,
                slot.raw,
                status
            );
        }
    }

    fn reconcile_on_main_thread(frontmost: Option<i32>, install_observer: bool) {
        let session = current_session();
        let desired = current_desired();

        CARBON_STATE.with(|cell| {
            let Ok(mut state) = cell.try_borrow_mut() else {
                log::warn!("Hotkey(macOS): skipped re-entrant reconcile on main thread.");
                return;
            };

            if install_observer {
                ensure_workspace_observer(&mut state);
            }

            let Some(resolved) =
                desired.filter(|_| should_register_hotkeys(session.as_ref(), frontmost))
            else {
                unregister_slot(&mut state.check_ref, "checkNearestKey");
                unregister_slot(&mut state.view_ref, "viewNearestKey");
                state.applied = None;
                return;
            };

            let needs_handler = resolved.check.combo.is_some() || resolved.view.combo.is_some();
            if state.applied.as_ref() == Some(&resolved)
                && (!needs_handler || !state.handler.is_null())
            {
                return;
            }
            if needs_handler && !ensure_handler(&mut state) {
                state.applied = None;
                return;
            }

            unregister_slot(&mut state.check_ref, "checkNearestKey");
            unregister_slot(&mut state.view_ref, "viewNearestKey");

            let mut check_ref = ptr::null_mut();
            let mut view_ref = ptr::null_mut();
            register_slot(
                &resolved.check,
                HOTKEY_ID_CHECK,
                "checkNearestKey",
                &mut check_ref,
                false,
            );
            register_slot(
                &resolved.view,
                HOTKEY_ID_VIEW,
                "viewNearestKey",
                &mut view_ref,
                resolved.view_conflict,
            );
            state.check_ref = check_ref;
            state.view_ref = view_ref;
            state.applied =
                if registration_succeeded(&resolved, !check_ref.is_null(), !view_ref.is_null()) {
                    Some(resolved)
                } else {
                    None
                };
        });
    }

    fn schedule_reconcile(app_handle: &AppHandle, install_observer: bool) {
        if let Err(e) = app_handle.run_on_main_thread(move || {
            reconcile_on_main_thread(frontmost_pid(), install_observer);
        }) {
            log::warn!(
                "Hotkey(macOS): failed to schedule hotkey reconciliation on main thread: {}",
                e
            );
        }
    }

    /// Updates desired hotkey bindings and reconciles Carbon registration on the
    /// macOS main thread. Hotkeys are only actually registered if a game is
    /// currently attached and frontmost; otherwise only the desired config is
    /// stored for the next game focus event.
    pub(crate) fn apply_config(app_handle: &AppHandle, config: &LocalStorageConfig) {
        let resolved = resolve_hotkeys(config);
        if let Ok(mut guard) = DESIRED_HOTKEYS.lock() {
            *guard = Some(resolved);
        }
        schedule_reconcile(app_handle, true);
    }

    /// Records the active game tracking session, ensures the NSWorkspace focus
    /// observer is installed, and immediately registers hotkeys if the game is
    /// already frontmost.
    pub(crate) fn set_active_session(
        app_handle: &AppHandle,
        game_pid: i32,
        tx: mpsc::Sender<CollectorMessage>,
    ) -> u64 {
        let id = record_active_session(game_pid, tx);
        schedule_reconcile(app_handle, true);
        id
    }

    /// Clears the tracking session only if `session_id` still matches the active
    /// one, immediately unregistering any Carbon hotkeys on the main thread.
    pub(crate) fn clear_active_session(app_handle: &AppHandle, session_id: u64) {
        if remove_active_session(session_id) {
            schedule_reconcile(app_handle, false);
        }
    }

    /// Unregisters all hotkeys, removes the Carbon event handler, and detaches
    /// the NSWorkspace observer. Must be called on the main thread when the
    /// application exits.
    pub(crate) fn shutdown() {
        if let Ok(mut guard) = ACTIVE_SESSION.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = DESIRED_HOTKEYS.lock() {
            *guard = None;
        }
        CARBON_STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            unregister_slot(&mut state.check_ref, "checkNearestKey");
            unregister_slot(&mut state.view_ref, "viewNearestKey");
            if !state.handler.is_null() {
                let status = unsafe { RemoveEventHandler(state.handler) };
                state.handler = ptr::null_mut();
                if status != NO_ERR {
                    log::warn!(
                        "Hotkey(macOS): RemoveEventHandler failed (OSStatus={}).",
                        status
                    );
                }
            }
            remove_workspace_observer(&mut state);
            state.applied = None;
        });
    }

    #[cfg(test)]
    pub(super) fn exercise_workspace_observer_lifecycle() -> bool {
        CARBON_STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            let first = ensure_workspace_observer(&mut state);
            let second = ensure_workspace_observer(&mut state);
            let installed = !state.workspace_observer.is_null();
            remove_workspace_observer(&mut state);
            let cleared = state.workspace_observer.is_null();
            // Second removal must be a safe no-op.
            remove_workspace_observer(&mut state);
            first && second && installed && cleared && state.workspace_observer.is_null()
        })
    }
}

#[cfg(target_os = "macos")]
pub(crate) use runtime::{apply_config, clear_active_session, set_active_session, shutdown};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const KEYS_JSON: &str = include_str!("../../../../src/lib/logic/hotkey-keys.json");

    #[test]
    fn parse_defaults_and_combinations() {
        let f1 = parse("F1").unwrap();
        assert_eq!(f1.keycode, 0x7A);
        assert_eq!(f1.modifiers, 0);
        assert_eq!(
            parse("F9"),
            Some(KeyCombo {
                keycode: 0x65,
                modifiers: 0
            })
        );
        assert_eq!(
            parse("F10"),
            Some(KeyCombo {
                keycode: 0x6D,
                modifiers: 0
            })
        );
        assert_eq!(
            parse("F12"),
            Some(KeyCombo {
                keycode: 0x6F,
                modifiers: 0
            })
        );
        assert_eq!(
            parse("Q"),
            Some(KeyCombo {
                keycode: 0x0C,
                modifiers: 0
            })
        );
        assert_eq!(
            parse("Ctrl+Alt+Shift+Q"),
            Some(KeyCombo {
                keycode: 0x0C,
                modifiers: MOD_CONTROL | MOD_OPTION | MOD_SHIFT
            })
        );
        assert_eq!(
            parse("Alt+F9"),
            Some(KeyCombo {
                keycode: 0x65,
                modifiers: MOD_OPTION
            })
        );
        assert_eq!(
            parse("Shift+-"),
            Some(KeyCombo {
                keycode: 0x1B,
                modifiers: MOD_SHIFT
            })
        );
        assert_eq!(
            parse("Ctrl+Num+"),
            Some(KeyCombo {
                keycode: 0x45,
                modifiers: MOD_CONTROL
            })
        );
    }

    #[test]
    fn parse_rejects_invalid_and_unsupported_keys() {
        for bad in [
            "",
            "Ctrl",
            "Ctrl+",
            "F0",
            "F21",
            "F24",
            "F25",
            "f9",
            "Shift+Ctrl+Q",
            "Ctrl+Q+W",
            "Cmd+F9",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_hotkey_keys_json_entry_maps_uniquely() {
        #[derive(serde::Deserialize)]
        struct KeyEntry {
            name: String,
        }
        let entries: Vec<KeyEntry> = serde_json::from_str(KEYS_JSON).unwrap();
        let unsupported = HashSet::from(["F21", "F22", "F23", "F24"]);
        let mut seen_keycodes = HashSet::new();

        for entry in entries {
            if unsupported.contains(entry.name.as_str()) {
                assert_eq!(mac_keycode(&entry.name), None, "{}", entry.name);
                continue;
            }
            let code = mac_keycode(&entry.name)
                .unwrap_or_else(|| panic!("missing macOS keycode for {:?}", entry.name));
            assert!(
                seen_keycodes.insert(code),
                "duplicate macOS keycode 0x{code:02X} for {:?}",
                entry.name
            );
        }
    }

    #[test]
    fn resolve_defaults_empty_and_unknown() {
        let mut config = LocalStorageConfig::default();
        let resolved = resolve_hotkeys(&config);
        assert_eq!(resolved.check.raw, "F9");
        assert_eq!(resolved.view.raw, "F10");
        assert_eq!(resolved.check.combo, parse("F9"));
        assert_eq!(resolved.view.combo, parse("F10"));
        assert!(!resolved.view_conflict);
        assert!(!resolved.check.unknown);
        assert!(!resolved.view.unknown);

        config.view_nearest_key = Some("".into());
        let resolved = resolve_hotkeys(&config);
        assert_eq!(resolved.check.raw, "F9");
        assert_eq!(resolved.view.raw, "");
        assert_eq!(resolved.check.combo, parse("F9"));
        assert_eq!(resolved.view.combo, None);
        assert!(!resolved.view.unknown);
        assert!(!resolved.view_conflict);

        config.check_nearest_key = Some("nonsense".into());
        let resolved = resolve_hotkeys(&config);
        assert_eq!(resolved.check.raw, "nonsense");
        assert_eq!(resolved.check.combo, None);
        assert!(resolved.check.unknown);
    }

    #[test]
    fn resolve_duplicate_keys_prefers_check() {
        let config = LocalStorageConfig {
            check_nearest_key: Some("F9".into()),
            view_nearest_key: Some("F9".into()),
            ..Default::default()
        };
        let resolved = resolve_hotkeys(&config);
        assert_eq!(resolved.check.raw, "F9");
        assert_eq!(resolved.view.raw, "F9");
        assert_eq!(resolved.check.combo, parse("F9"));
        assert_eq!(resolved.view.combo, None);
        assert!(resolved.view_conflict);

        let distinct = LocalStorageConfig {
            check_nearest_key: Some("F9".into()),
            view_nearest_key: Some("Ctrl+F9".into()),
            ..Default::default()
        };
        let resolved = resolve_hotkeys(&distinct);
        assert_eq!(resolved.check.combo, parse("F9"));
        assert_eq!(resolved.view.combo, parse("Ctrl+F9"));
        assert!(!resolved.view_conflict);
    }

    #[test]
    fn registration_only_active_when_attached_and_frontmost() {
        let (tx, _rx) = mpsc::channel(1);
        let session = TrackingSession { game_pid: 4242, tx };

        assert!(!should_register_hotkeys(None, None));
        assert!(!should_register_hotkeys(None, Some(4242)));
        assert!(!should_register_hotkeys(Some(&session), None));
        assert!(!should_register_hotkeys(Some(&session), Some(9999)));
        assert!(should_register_hotkeys(Some(&session), Some(4242)));
    }

    #[test]
    fn registration_cache_requires_every_requested_slot() {
        let both = resolve_hotkeys(&LocalStorageConfig::default());
        assert!(registration_succeeded(&both, true, true));
        assert!(!registration_succeeded(&both, true, false));
        assert!(!registration_succeeded(&both, false, true));
        assert!(!registration_succeeded(&both, false, false));

        let check_only = resolve_hotkeys(&LocalStorageConfig {
            check_nearest_key: Some("F9".into()),
            view_nearest_key: Some("".into()),
            ..Default::default()
        });
        assert!(registration_succeeded(&check_only, true, false));
        assert!(!registration_succeeded(&check_only, false, false));

        let duplicate = resolve_hotkeys(&LocalStorageConfig {
            check_nearest_key: Some("F9".into()),
            view_nearest_key: Some("F9".into()),
            ..Default::default()
        });
        assert!(registration_succeeded(&duplicate, true, false));
        assert!(!registration_succeeded(&duplicate, false, false));

        let disabled = resolve_hotkeys(&LocalStorageConfig {
            check_nearest_key: Some("".into()),
            view_nearest_key: Some("".into()),
            ..Default::default()
        });
        assert!(registration_succeeded(&disabled, false, false));
    }

    #[test]
    fn dispatch_guard_requires_tracking_and_game_focus() {
        assert_eq!(
            dispatch_hotkey(HotkeyAction::CheckNearest, None, Some(1234)),
            DispatchOutcome::NotTracking
        );

        let (tx, mut rx) = mpsc::channel(4);
        let session = TrackingSession { game_pid: 1234, tx };

        assert_eq!(
            dispatch_hotkey(HotkeyAction::CheckNearest, Some(&session), None),
            DispatchOutcome::NotFrontmost
        );
        assert_eq!(
            dispatch_hotkey(HotkeyAction::ViewNearest, Some(&session), Some(9999)),
            DispatchOutcome::NotFrontmost
        );
        assert!(rx.try_recv().is_err());

        assert_eq!(
            dispatch_hotkey(HotkeyAction::CheckNearest, Some(&session), Some(1234)),
            DispatchOutcome::Sent
        );
        assert_eq!(
            dispatch_hotkey(HotkeyAction::ViewNearest, Some(&session), Some(1234)),
            DispatchOutcome::Sent
        );
        assert!(matches!(rx.try_recv(), Ok(CollectorMessage::CheckNearest)));
        assert!(matches!(rx.try_recv(), Ok(CollectorMessage::ViewNearest)));

        drop(rx);
        assert_eq!(
            dispatch_hotkey(HotkeyAction::CheckNearest, Some(&session), Some(1234)),
            DispatchOutcome::ChannelClosed
        );
    }

    #[test]
    fn dispatch_reports_channel_full() {
        let (tx, _rx) = mpsc::channel(1);
        let session = TrackingSession { game_pid: 1234, tx };

        assert_eq!(
            dispatch_hotkey(HotkeyAction::CheckNearest, Some(&session), Some(1234)),
            DispatchOutcome::Sent
        );
        assert_eq!(
            dispatch_hotkey(HotkeyAction::ViewNearest, Some(&session), Some(1234)),
            DispatchOutcome::ChannelFull
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn session_id_prevents_stale_clear() {
        let (tx1, _rx1) = mpsc::channel(1);
        let (tx2, _rx2) = mpsc::channel(1);
        let id1 = runtime::record_active_session(100, tx1);
        let id2 = runtime::record_active_session(200, tx2);

        // Stale cleanup from session 1 must not clobber session 2.
        assert!(!runtime::remove_active_session(id1));
        assert_eq!(runtime::current_session().map(|s| s.game_pid), Some(200));

        assert!(runtime::remove_active_session(id2));
        assert!(runtime::current_session().is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn frontmost_pid_is_queryable() {
        // In a GUI session this returns Some(pid); in headless CI it may return None,
        // so we verify it never crashes and always yields a positive pid when present.
        if let Some(pid) = runtime::frontmost_pid() {
            assert!(pid > 0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn workspace_observer_installs_and_removes_cleanly() {
        assert!(runtime::exercise_workspace_observer_lifecycle());
    }
}
