//! The "check the nearest pin" and "show its description" keys (spec 0017).
//! They work only while the game window is in front, and are polled rather than registered: a registered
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
use crate::config::LocalStorageConfig;
use crate::game_launcher::GAME_PROCESS_NAME;

const POLL: Duration = Duration::from_millis(30);
/// Used when config.json has no `checkNearestKey` or `viewNearestKey`.
const DEFAULT_CHECK_KEY: &str = "F9";
const DEFAULT_VIEW_KEY: &str = "F10";
/// Key names and virtual-key codes, shared with the settings page.
const KEYS: &str = include_str!("../../../../src/lib/logic/hotkey-keys.json");

const CTRL: u32 = 1 << 16;
const ALT: u32 = 1 << 17;
const SHIFT: u32 = 1 << 18;
/// The value of a `HotkeyCode` that is switched off.
const OFF: u32 = 0;

/// The hotkeys to watch.
#[derive(Clone, Default)]
pub struct Hotkeys {
    check: HotkeyCode,
    view: HotkeyCode,
}

impl Hotkeys {
    pub fn set(&self, config: &LocalStorageConfig) {
        let key = |value: &Option<String>, default: &str| {
            value.clone().unwrap_or_else(|| default.to_string())
        };
        self.check
            .set(&key(&config.check_nearest_key, DEFAULT_CHECK_KEY));
        self.view
            .set(&key(&config.view_nearest_key, DEFAULT_VIEW_KEY));
    }
}

/// One hotkey, shared so a settings change applies to a running
/// watcher. One number, so a change is never seen half done: the virtual-key
/// code in the low 16 bits, the modifiers above it.
#[derive(Clone, Default)]
struct HotkeyCode(Arc<AtomicU32>);

impl HotkeyCode {
    /// An empty or unknown hotkey means off.
    fn set(&self, hotkey: &str) {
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

/// Which of [check, view] a tick's presses set off. One press can match both,
/// as F9 and Ctrl+F9 do with Ctrl held: the one with more modifiers is meant,
/// and the check wins a tie.
fn winners(pressed: [Option<u32>; 2]) -> [bool; 2] {
    match pressed {
        [Some(check), Some(view)] if check & 0xFFFF == view & 0xFFFF => {
            let view_wins = (view >> 16).count_ones() > (check >> 16).count_ones();
            [!view_wins, view_wins]
        }
        _ => pressed.map(|code| code.is_some()),
    }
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
    hotkeys: Hotkeys,
    tx: mpsc::Sender<CollectorMessage>,
    cancel: CancellationToken,
) {
    let Some(game_pid) = find_pid_by_name(GAME_PROCESS_NAME) else {
        log::warn!("Hotkey: game process not found, not watching.");
        return;
    };
    let mut detectors = [PressDetector::new(), PressDetector::new()];
    let mut ticks = tokio::time::interval(POLL);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = ticks.tick() => {}
        }
        let in_front = foreground_pid() == game_pid;
        let mut pressed = [None, None];
        for (i, code) in [hotkeys.check.get(), hotkeys.view.get()]
            .into_iter()
            .enumerate()
        {
            match code {
                Some(code) if in_front => {
                    if detectors[i].step(is_down((code & 0xFFFF) as i32))
                        && modifiers_match(code, held_modifiers())
                    {
                        pressed[i] = Some(code);
                    }
                }
                _ => detectors[i].skip(),
            }
        }
        let [check, view] = winners(pressed);
        for (fires, message) in [
            (check, CollectorMessage::CheckNearest),
            (view, CollectorMessage::ViewNearest),
        ] {
            if fires {
                log::info!("Hotkey pressed.");
                if tx.send(message).await.is_err() {
                    return;
                }
            }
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
        code.set("Ctrl+F5");
        assert_eq!(code.get(), Some(CTRL | 0x74));
        code.set("");
        assert_eq!(code.get(), None);
        code.set("nonsense");
        assert_eq!(code.get(), None);
    }

    #[test]
    fn a_missing_key_is_the_default_and_an_empty_one_is_off() {
        let hotkeys = Hotkeys::default();
        let mut config = LocalStorageConfig::default();
        hotkeys.set(&config);
        assert_eq!(hotkeys.check.get(), Some(0x78));
        assert_eq!(hotkeys.view.get(), Some(0x79));
        config.view_nearest_key = Some("".into());
        hotkeys.set(&config);
        assert_eq!(hotkeys.check.get(), Some(0x78));
        assert_eq!(hotkeys.view.get(), None);
    }

    #[test]
    fn one_press_sets_off_one_of_two_like_hotkeys() {
        let (f9, f10) = (parse("F9"), parse("F10"));
        let ctrl_f9 = parse("Ctrl+F9");
        assert_eq!(winners([None, None]), [false, false]);
        assert_eq!(winners([f9, None]), [true, false]);
        assert_eq!(winners([None, f10]), [false, true]);
        assert_eq!(winners([f9, f10]), [true, true]);
        assert_eq!(winners([f9, ctrl_f9]), [false, true]);
        assert_eq!(winners([ctrl_f9, f9]), [true, false]);
        assert_eq!(winners([f9, f9]), [true, false], "set to the same key");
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
