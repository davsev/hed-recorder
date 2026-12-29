//! Keeps Hed around so that it notices calls: one copy runs, it stays in the menu bar when its
//! window is closed, and it can open by itself when the person signs in.

pub mod login;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[path = "tray.rs"]
mod tray;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod tray {
    /// Linux desktops don't all have a place for such an icon.
    pub struct Tray;
    impl Tray {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn update(&mut self, _recording: bool) {}
    }
}

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub use tray::Tray;

use crate::settings::config_dir;

/// Start without showing the window, as when the person signs in.
pub const FLAG: &str = "--background";

/// What the menu bar icon, or a second copy of Hed, wants from the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Show,
    /// Start a meeting, or stop the one being recorded.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    Record,
    Quit,
}

static ASKED: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
static ONLY_COPY: OnceLock<File> = OnceLock::new();

/// Call once, on the main thread, when the app has started.
pub fn start(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
    #[cfg(target_os = "macos")]
    mac::answer_reopen();
}

pub fn ask(what: Ask) {
    if let Ok(mut asked) = ASKED.lock() {
        asked.push(what);
    }
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// What was asked since the last time.
pub fn asked() -> Vec<Ask> {
    let mut all = ASKED
        .lock()
        .map(|mut a| std::mem::take(&mut *a))
        .unwrap_or_default();
    if let Ok(word) = std::fs::read_to_string(message()) {
        let _ = std::fs::remove_file(message());
        all.push(if word == "quit" { Ask::Quit } else { Ask::Show });
    }
    all
}

/// Where a second copy leaves its message for the first.
fn message() -> PathBuf {
    config_dir().join("message")
}

/// Whether this is the only copy running; it stays so until it ends. True too when that
/// can't be known.
pub fn only_copy() -> bool {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(file) = File::create(dir.join("running")) else {
        return true;
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => false,
        // The system lets go of the lock when the program ends, even in a crash.
        _ => {
            let _ = std::fs::remove_file(message());
            let _ = ONLY_COPY.set(file);
            true
        }
    }
}

/// Asks the copy that is running to show its window, or to quit.
pub fn tell_running(quit: bool) {
    if let Err(e) = std::fs::write(message(), if quit { "quit" } else { "show" }) {
        log::warn!("telling the running Hed: {e}");
    }
}

/// Without a window Hed is only in the menu bar, not in the Dock.
pub fn show_in_dock(show: bool) {
    #[cfg(target_os = "macos")]
    mac::show_in_dock(show);
    #[cfg(not(target_os = "macos"))]
    let _ = show;
}

/// Lets the small window show over a call that fills the screen.
pub fn float_over_full_screen() {
    #[cfg(target_os = "macos")]
    mac::float_over_full_screen();
}
