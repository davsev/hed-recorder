//! Clicking Hed's small window takes the keyboard from the app being used. This gives it
//! back, so dictated text is pasted where the person was typing.

use std::sync::atomic::{AtomicU64, Ordering};

/// The app (or window) used before Hed: a process on macOS, a window elsewhere.
static LAST: AtomicU64 = AtomicU64::new(0);

/// Call now and then while Hed itself isn't in front.
pub fn remember() {
    if let Some(app) = platform::front() {
        LAST.store(app, Ordering::Relaxed);
    }
}

pub fn give_back() {
    let app = LAST.load(Ordering::Relaxed);
    if app != 0 {
        platform::bring_front(app);
    }
}

/// Whether this system lets one app do that.
pub fn supported() -> bool {
    platform::supported()
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

    pub fn supported() -> bool {
        true
    }

    pub fn front() -> Option<u64> {
        let pid = NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .processIdentifier();
        (pid > 0 && pid as u32 != std::process::id()).then_some(pid as u64)
    }

    pub fn bring_front(pid: u64) {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid as i32)
        {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };

    pub fn supported() -> bool {
        true
    }

    pub fn front() -> Option<u64> {
        // SAFETY: plain queries; a window that has closed gives a process id of zero.
        unsafe {
            let window = GetForegroundWindow();
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            (pid != 0 && pid != std::process::id()).then_some(window as u64)
        }
    }

    pub fn bring_front(window: u64) {
        // SAFETY: Windows checks the handle; a stale one only makes the call fail.
        unsafe {
            SetForegroundWindow(window as _);
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::sync::OnceLock;

    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window,
    };
    use x11rb::rust_connection::RustConnection;

    struct X {
        connection: RustConnection,
        root: Window,
        active: Atom,
        pid: Atom,
    }

    fn x() -> Option<&'static X> {
        static X11: OnceLock<Option<X>> = OnceLock::new();
        X11.get_or_init(|| {
            // Wayland doesn't let an app see or change which window is in front.
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                return None;
            }
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = connection.setup().roots.get(screen)?.root;
            let atom =
                |name: &[u8]| Some(connection.intern_atom(false, name).ok()?.reply().ok()?.atom);
            let (active, pid) = (atom(b"_NET_ACTIVE_WINDOW")?, atom(b"_NET_WM_PID")?);
            Some(X {
                connection,
                root,
                active,
                pid,
            })
        })
        .as_ref()
    }

    fn number(x: &X, window: Window, property: Atom) -> Option<u32> {
        let reply = x
            .connection
            .get_property(false, window, property, AtomEnum::ANY, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        reply.value32()?.next()
    }

    pub fn supported() -> bool {
        x().is_some()
    }

    pub fn front() -> Option<u64> {
        let x = x()?;
        let window = number(x, x.root, x.active).filter(|w| *w != 0)?;
        (number(x, window, x.pid) != Some(std::process::id())).then_some(window as u64)
    }

    pub fn bring_front(window: u64) {
        let Some(x) = x() else { return };
        // 2: asked for by the person, so window managers don't hold it back.
        let message = ClientMessageEvent::new(32, window as Window, x.active, [2, 0, 0, 0, 0]);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let _ = x.connection.send_event(false, x.root, mask, message);
        let _ = x.connection.flush();
    }
}
