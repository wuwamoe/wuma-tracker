//! The "check the nearest pin" key (spec 0017). It works only while the game
//! window is in front, and is polled rather than registered: a registered
//! hotkey would swallow the key in every other app. The game sees it too.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use winapi::um::winuser::{
    GetAsyncKeyState, GetForegroundWindow, GetWindowThreadProcessId, VK_CONTROL, VK_MENU, VK_SHIFT,
};

use super::driver_client::find_pid_by_name;
use crate::collector::CollectorMessage;
use crate::game_launcher::GAME_PROCESS_NAME;

const POLL: Duration = Duration::from_millis(30);
/// Used when config.json has no `checkNearestKey`.
const DEFAULT_KEY: &str = "F9";
/// Key names and virtual-key codes, shared with the settings page.
const KEYS: &str = include_str!("../../../../src/lib/logic/hotkey-keys.json");

const CTRL: u32 = 1 << 16;
const ALT: u32 = 1 << 17;
const SHIFT: u32 = 1 << 18;
/// The value of a `HotkeyCode` that is switched off.
const OFF: u32 = 0;

/// The hotkey to watch, shared so a settings change applies to a running
/// watcher. One number, so a change is never seen half done: the virtual-key
/// code in the low 16 bits, the modifiers above it.
#[derive(Clone, Default)]
pub struct HotkeyCode(Arc<AtomicU32>);

impl HotkeyCode {
    /// `checkNearestKey` from config.json: absent means the default key, and
    /// an empty or unknown one means off.
    pub fn set(&self, hotkey: Option<&str>) {
        let hotkey = hotkey.unwrap_or(DEFAULT_KEY);
        let code = parse(hotkey).unwrap_or(OFF);
        if code == OFF && !hotkey.is_empty() {
            log::warn!("Hotkey: unknown key {hotkey:?}, switched off.");
        }
        self.0.store(code, Ordering::Relaxed);
    }

    fn get(&self) -> Option<u32> {
        Some(self.0.load(Ordering::Relaxed)).filter(|&code| code != OFF)
    }
}

/// `Ctrl+Alt+Shift+<key>`, each modifier optional, in that order.
fn parse(hotkey: &str) -> Option<u32> {
    #[derive(serde::Deserialize)]
    struct Key {
        name: String,
        vk: u32,
    }

    let mut modifiers = 0;
    let mut name = hotkey;
    for (prefix, bit) in [("Ctrl+", CTRL), ("Alt+", ALT), ("Shift+", SHIFT)] {
        if let Some(rest) = name.strip_prefix(prefix) {
            modifiers |= bit;
            name = rest;
        }
    }
    let keys: Vec<Key> = serde_json::from_str(KEYS).ok()?;
    let key = keys.into_iter().find(|key| key.name == name)?;
    Some(modifiers | key.vk)
}

/// Whether the modifiers `held` go with the hotkey. Extra Ctrl or Shift is
/// fine, the player may be holding it to move; Alt is not, since Alt+F9 is
/// NVIDIA's record shortcut.
fn modifiers_match(code: u32, held: u32) -> bool {
    let wanted = code & (CTRL | ALT | SHIFT);
    held & wanted == wanted && held & ALT == wanted & ALT
}

fn held_modifiers() -> u32 {
    [(VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_SHIFT, SHIFT)]
        .into_iter()
        .filter(|&(vk, _)| is_down(vk))
        .fold(0, |held, (_, bit)| held | bit)
}

/// Turns key states into presses: one per push, however long it is held.
struct PressDetector {
    was_down: bool,
}

impl PressDetector {
    fn new() -> Self {
        Self { was_down: true }
    }

    fn step(&mut self, is_down: bool) -> bool {
        let pressed = is_down && !self.was_down;
        self.was_down = is_down;
        pressed
    }

    /// The key was not looked at. A key already held when watching resumes is
    /// not a press.
    fn skip(&mut self) {
        self.was_down = true;
    }
}

fn is_down(vk: i32) -> bool {
    // The high bit, so the i16 is negative.
    unsafe { GetAsyncKeyState(vk) < 0 }
}

fn foreground_pid() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid
}

/// Reports presses until `cancel`. Runs alongside the collection loop, so only
/// while the game is attached.
pub async fn watch(
    code: HotkeyCode,
    tx: mpsc::Sender<CollectorMessage>,
    cancel: CancellationToken,
) {
    let Some(game_pid) = find_pid_by_name(GAME_PROCESS_NAME) else {
        log::warn!("Hotkey: game process not found, not watching.");
        return;
    };
    let mut detector = PressDetector::new();
    let mut ticks = tokio::time::interval(POLL);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = ticks.tick() => {}
        }
        match code.get() {
            Some(code) if foreground_pid() == game_pid => {
                let is_down = is_down((code & 0xFFFF) as i32);
                if detector.step(is_down) && modifiers_match(code, held_modifiers()) {
                    log::info!("Hotkey pressed.");
                    if tx.send(CollectorMessage::CheckNearest).await.is_err() {
                        return;
                    }
                }
            }
            _ => detector.skip(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_names() {
        assert_eq!(parse("F1"), Some(0x70));
        assert_eq!(parse("F9"), Some(0x78));
        assert_eq!(parse("Q"), Some(0x51));
        assert_eq!(parse("Ctrl+Alt+Shift+Q"), Some(CTRL | ALT | SHIFT | 0x51));
        assert_eq!(parse("Shift+-"), Some(SHIFT | 0xBD));
        assert_eq!(parse("Ctrl+Num+"), Some(CTRL | 0x6B));
        for bad in [
            "",
            "Ctrl",
            "Ctrl+",
            "F0",
            "F25",
            "f9",
            "Shift+Ctrl+Q",
            "Ctrl+Q+W",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn config_value_to_code() {
        let code = HotkeyCode::default();
        assert_eq!(code.get(), None);
        code.set(None);
        assert_eq!(code.get(), Some(0x78));
        code.set(Some("Ctrl+F5"));
        assert_eq!(code.get(), Some(CTRL | 0x74));
        code.set(Some(""));
        assert_eq!(code.get(), None);
        code.set(Some("nonsense"));
        assert_eq!(code.get(), None);
    }

    #[test]
    fn modifiers() {
        let f9 = parse("F9").unwrap();
        assert!(modifiers_match(f9, 0));
        assert!(modifiers_match(f9, SHIFT), "sprinting");
        assert!(!modifiers_match(f9, ALT), "NVIDIA's shortcut");

        let combo = parse("Ctrl+Alt+Q").unwrap();
        assert!(modifiers_match(combo, CTRL | ALT));
        assert!(!modifiers_match(combo, CTRL));
        assert!(!modifiers_match(combo, ALT));
        assert!(!modifiers_match(combo, 0));
    }

    #[test]
    fn one_press_per_push() {
        let mut d = PressDetector::new();
        assert!(!d.step(true), "held since before watching");
        assert!(!d.step(false));
        assert!(d.step(true));
        assert!(!d.step(true), "still held");
        assert!(!d.step(false));
        assert!(d.step(true));
    }

    #[test]
    fn key_held_while_switching_to_the_game_is_no_press() {
        let mut d = PressDetector::new();
        d.step(false);
        d.skip();
        assert!(!d.step(true));
        assert!(!d.step(false));
        assert!(d.step(true));
    }
}
