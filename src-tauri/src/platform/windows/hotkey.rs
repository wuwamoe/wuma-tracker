//! The "check the nearest pin" key (spec 0017). It works only while the game
//! window is in front, and is polled rather than registered: a registered
//! hotkey would swallow the key in every other app. The game sees it too.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use winapi::um::winuser::{
    GetAsyncKeyState, GetForegroundWindow, GetWindowThreadProcessId, VK_F1, VK_MENU,
};

use super::driver_client::find_pid_by_name;
use crate::collector::CollectorMessage;
use crate::game_launcher::GAME_PROCESS_NAME;

const POLL: Duration = Duration::from_millis(30);
/// Used when config.json has no `checkNearestKey`.
const DEFAULT_KEY: &str = "F9";
/// The value of a `HotkeyCode` that is switched off.
const OFF: i32 = 0;

/// The virtual-key code to watch, shared so a settings change applies to a
/// running watcher.
#[derive(Clone, Default)]
pub struct HotkeyCode(Arc<AtomicI32>);

impl HotkeyCode {
    /// `checkNearestKey` from config.json: absent means the default key, and
    /// an empty or unknown name means off.
    pub fn set(&self, name: Option<&str>) {
        let code = vk_code(name.unwrap_or(DEFAULT_KEY)).unwrap_or(OFF);
        self.0.store(code, Ordering::Relaxed);
    }

    fn get(&self) -> Option<i32> {
        Some(self.0.load(Ordering::Relaxed)).filter(|&code| code != OFF)
    }
}

/// `F1` to `F12`.
fn vk_code(name: &str) -> Option<i32> {
    let n: i32 = name.strip_prefix('F')?.parse().ok()?;
    (1..=12).contains(&n).then(|| VK_F1 + n - 1)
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
            Some(vk) if foreground_pid() == game_pid => {
                // Alt+F9 is NVIDIA's record shortcut, not ours.
                if detector.step(is_down(vk)) && !is_down(VK_MENU) {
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
    fn key_names() {
        assert_eq!(vk_code("F1"), Some(0x70));
        assert_eq!(vk_code("F9"), Some(0x78));
        assert_eq!(vk_code("F12"), Some(0x7B));
        for bad in ["", "F", "F0", "F13", "f9", "A", "9"] {
            assert_eq!(vk_code(bad), None, "{bad}");
        }
    }

    #[test]
    fn config_value_to_code() {
        let code = HotkeyCode::default();
        assert_eq!(code.get(), None);
        code.set(None);
        assert_eq!(code.get(), Some(0x78));
        code.set(Some("F5"));
        assert_eq!(code.get(), Some(0x74));
        code.set(Some(""));
        assert_eq!(code.get(), None);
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
