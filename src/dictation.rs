//! Push-to-talk dictation into any app: hold the shortcut, speak, let go, and the text is
//! pasted where the cursor is. A quick tap starts it hands-free; tap again to finish.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use enigo::{Direction, Enigo, Key, Keyboard};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::audio::{self, Capture, RATE};
use crate::bus::{AppEvent, Bus, DictationState};
use crate::llm::{self, LlmConfig};
use crate::settings::Settings;
use crate::transcribe::Transcriber;

pub const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "Control+Option+Space"
} else {
    "Ctrl+Shift+Space"
};
/// The shortcut's keys, one by one.
pub const KEYS: [&str; 3] =
    if cfg!(target_os = "macos") { ["Control", "Option", "Space"] } else { ["Ctrl", "Shift", "Space"] };
const TAP: Duration = Duration::from_millis(350);
const MAX_LENGTH: Duration = Duration::from_secs(180);

pub fn hotkey() -> HotKey {
    let mods = if cfg!(target_os = "macos") {
        Modifiers::CONTROL | Modifiers::ALT
    } else {
        Modifiers::CONTROL | Modifiers::SHIFT
    };
    HotKey::new(Some(mods), Code::Space)
}

/// Starts and finishes dictation from a button, and tells how loud the voice is.
#[derive(Clone, Default)]
pub struct Control {
    pressed: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
}

impl Control {
    /// Starts hands-free dictation, or finishes it.
    pub fn press(&self) {
        self.pressed.store(true, Ordering::Relaxed);
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

/// Registers the shortcut and starts listening. Must run on the main thread. The manager
/// has to stay alive for the shortcut to keep working.
pub fn start(
    settings: Arc<Mutex<Settings>>,
    transcriber: Transcriber,
    bus: Bus,
    control: Control,
) -> Result<GlobalHotKeyManager, String> {
    let key = hotkey();
    let id = key.id();
    // The button works even when the shortcut doesn't.
    std::thread::Builder::new()
        .name("dictation".into())
        .spawn(move || run(id, settings, transcriber, bus, control))
        .map_err(|e| e.to_string())?;
    let manager = GlobalHotKeyManager::new()
        .map_err(|e| crate::tr!("Dictation shortcut unavailable: {e}", "קיצור ההכתבה לא זמין: {e}"))?;
    manager.register(key).map_err(|_| {
        crate::tr!(
            "Couldn't set {SHORTCUT} for dictation (another app may use it)",
            "לא ניתן להגדיר את {SHORTCUT} להכתבה (אולי אפליקציה אחרת משתמשת בו)"
        )
    })?;
    Ok(manager)
}

struct Recording {
    capture: Capture,
    since: Instant,
    hands_free: bool,
}

fn run(id: u32, settings: Arc<Mutex<Settings>>, transcriber: Transcriber, bus: Bus, control: Control) {
    let events = GlobalHotKeyEvent::receiver();
    let mut clipboard = arboard::Clipboard::new().ok();
    let mut rec: Option<Recording> = None;
    loop {
        let event = events
            .recv_timeout(Duration::from_millis(100))
            .ok()
            .filter(|e| e.id == id);
        let current = settings.lock().map(|s| s.clone()).unwrap_or_default();
        // The button works like a quick tap: press to start, press again to finish.
        let button = control.pressed.swap(false, Ordering::Relaxed);
        let press = button || event.as_ref().is_some_and(|e| e.state == HotKeyState::Pressed);
        match (press, rec.as_mut()) {
            (true, None) if button || current.dictation_enabled => {
                match audio::open_mic(current.mic_device.as_deref()) {
                    Ok(capture) => {
                        rec = Some(Recording {
                            capture,
                            since: Instant::now(),
                            hands_free: button,
                        });
                        bus.send(AppEvent::Dictation(DictationState::Listening));
                    }
                    Err(e) => bus.send(AppEvent::Dictation(DictationState::Failed(format!(
                        "{e:#}"
                    )))),
                }
            }
            (true, Some(r)) if button || r.hands_free => {
                let r = rec.take().expect("checked");
                finish(r, &current, &transcriber, &bus, clipboard.as_mut());
            }
            (false, Some(r)) if event.is_some() && !r.hands_free => {
                if r.since.elapsed() < TAP {
                    r.hands_free = true;
                } else {
                    let r = rec.take().expect("checked");
                    finish(r, &current, &transcriber, &bus, clipboard.as_mut());
                }
            }
            _ => {}
        }
        let level = rec.as_ref().map_or(0, |r| r.capture.level_handle().load(Ordering::Relaxed));
        control.level.store(level, Ordering::Relaxed);
        if rec.as_ref().is_some_and(|r| r.since.elapsed() > MAX_LENGTH) {
            let r = rec.take().expect("checked");
            finish(r, &current, &transcriber, &bus, clipboard.as_mut());
        }
    }
}

fn finish(
    rec: Recording,
    settings: &Settings,
    transcriber: &Transcriber,
    bus: &Bus,
    clipboard: Option<&mut arboard::Clipboard>,
) {
    // Let the last syllable reach the buffer.
    std::thread::sleep(Duration::from_millis(150));
    let samples = rec.capture.take();
    drop(rec);
    if samples.len() < RATE as usize / 3 || audio::rms(&samples) < 0.002 {
        bus.send(AppEvent::Dictation(DictationState::Idle));
        return;
    }
    bus.send(AppEvent::Dictation(DictationState::Transcribing));
    let mut text = match transcriber.dictate(samples) {
        Ok(t) => t.trim().to_string(),
        Err(e) => {
            bus.send(AppEvent::Dictation(DictationState::Failed(format!(
                "{e:#}"
            ))));
            return;
        }
    };
    if text.is_empty() {
        bus.send(AppEvent::Dictation(DictationState::Idle));
        return;
    }
    if settings.dictation_ai_cleanup {
        match llm::clean_dictation(&LlmConfig::from(settings), &text, &settings.dictionary) {
            Ok(clean) if !clean.is_empty() => text = clean,
            Ok(_) => {}
            Err(e) => bus.send(AppEvent::Status(format!(
                "Pasted without AI clean-up: {e:#}"
            ))),
        }
    }
    match paste(&text, clipboard) {
        Ok(()) => bus.send(AppEvent::Dictation(DictationState::Pasted(text))),
        Err(e) => bus.send(AppEvent::Dictation(DictationState::Failed(format!(
            "Couldn't paste ({e}). The text is on the clipboard."
        )))),
    }
}

/// Puts the text on the clipboard, presses paste, then puts back what was there before.
fn paste(text: &str, clipboard: Option<&mut arboard::Clipboard>) -> anyhow::Result<()> {
    let clipboard = clipboard.ok_or_else(|| anyhow::anyhow!("no clipboard"))?;
    let previous = clipboard.get_text().ok();
    clipboard.set_text(text.to_string())?;
    std::thread::sleep(Duration::from_millis(60));
    let mut enigo = Enigo::new(&enigo::Settings::default())?;
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };
    enigo.key(modifier, Direction::Press)?;
    enigo.key(Key::Unicode('v'), Direction::Click)?;
    enigo.key(modifier, Direction::Release)?;
    std::thread::sleep(Duration::from_millis(400));
    if let Some(previous) = previous {
        let _ = clipboard.set_text(previous);
    }
    Ok(())
}
