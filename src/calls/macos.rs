//! Core Audio (macOS 14.2+) says which processes record; no permission is needed for that.
//! Window titles come from the Accessibility API, once the person allowed it.

use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};

use super::MicUser;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

type CFRef = *const c_void;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        id: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        id: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFRef);
    fn CFGetTypeID(cf: CFRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFStringCreateWithCString(allocator: CFRef, text: *const c_char, encoding: u32) -> CFRef;
    fn CFStringGetCString(text: CFRef, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFArrayGetCount(array: CFRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFRef, index: isize) -> CFRef;
    fn CFDictionaryCreate(
        allocator: CFRef,
        keys: *const CFRef,
        values: *const CFRef,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFRef;
    static kCFBooleanTrue: CFRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFRef;
    fn AXUIElementCreateApplication(pid: i32) -> CFRef;
    fn AXUIElementSetMessagingTimeout(element: CFRef, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: CFRef, attribute: CFRef, value: *mut CFRef) -> i32;
}

const UTF8: u32 = 0x0800_0100;
const SYSTEM_OBJECT: u32 = 1;

fn address(selector: &[u8; 4]) -> Address {
    Address {
        selector: u32::from_be_bytes(*selector),
        scope: u32::from_be_bytes(*b"glob"),
        element: 0,
    }
}

/// An owned Core Foundation object.
struct Owned(CFRef);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: `Owned` is only built from non-null objects this code has to release.
        unsafe { CFRelease(self.0) }
    }
}

/// `text` must be null or a live Core Foundation object.
unsafe fn string(text: CFRef) -> Option<String> {
    unsafe {
        if text.is_null() || CFGetTypeID(text) != CFStringGetTypeID() {
            return None;
        }
        let mut buffer = [0 as c_char; 2048];
        (CFStringGetCString(text, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) != 0).then(
            || {
                CStr::from_ptr(buffer.as_ptr())
                    .to_string_lossy()
                    .into_owned()
            },
        )
    }
}

/// Reads a property that is one `T`, which must match the property's type.
unsafe fn property<T: Copy>(object: u32, selector: &[u8; 4], empty: T) -> Option<T> {
    let mut value = empty;
    let mut size = size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address(selector),
            0,
            null(),
            &mut size,
            (&raw mut value).cast(),
        )
    };
    (status == 0 && size as usize == size_of::<T>()).then_some(value)
}

pub fn mic_users() -> anyhow::Result<Vec<MicUser>> {
    // kAudioHardwarePropertyProcessObjectList
    let list = address(b"prs#");
    let mut size = 0;
    // SAFETY: the pointers are valid for the call.
    let status =
        unsafe { AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &list, 0, null(), &mut size) };
    anyhow::ensure!(status == 0, "Noticing calls needs macOS 14.2 or newer");
    let mut objects = vec![0u32; size as usize / size_of::<u32>()];
    // SAFETY: `objects` holds `size` bytes, and Core Audio writes no more than that.
    let status = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &list,
            0,
            null(),
            &mut size,
            objects.as_mut_ptr().cast(),
        )
    };
    anyhow::ensure!(
        status == 0,
        "Couldn't ask macOS which apps use the microphone ({status})"
    );
    objects.truncate(size as usize / size_of::<u32>());
    Ok(objects
        .into_iter()
        .filter_map(|object| {
            // SAFETY: the types are those AudioHardware.h gives: UInt32, pid_t, and a CFString
            // the caller releases.
            unsafe {
                // kAudioProcessPropertyIsRunningInput, …PID, …BundleID
                property(object, b"piri", 0u32).filter(|on| *on != 0)?;
                let pid = property(object, b"ppid", 0i32)?;
                let bundle = property::<CFRef>(object, b"pbid", null())
                    .filter(|b| !b.is_null())
                    .map(Owned)?;
                Some(MicUser {
                    id: string(bundle.0)?,
                    pid: u32::try_from(pid).ok(),
                })
            }
        })
        .collect())
}

pub fn titles_allowed() -> bool {
    // SAFETY: takes no arguments.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Has macOS ask the person to allow Hed under Accessibility.
pub fn ask_for_titles() {
    // macOS remembers the exact build it allowed. After an update Hed is still on in that
    // list, but it doesn't count and macOS doesn't ask again, so Hed's own entry goes first.
    let reset = std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", "app.hed.Hed"])
        .output();
    if let Err(e) = reset {
        log::warn!("tccutil: {e}");
    }
    // SAFETY: the key and the value are constants that live forever, and the dictionary is
    // released after the call.
    unsafe {
        let options = CFDictionaryCreate(
            null(),
            &raw const kAXTrustedCheckOptionPrompt,
            &raw const kCFBooleanTrue,
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        if !options.is_null() {
            let options = Owned(options);
            AXIsProcessTrustedWithOptions(options.0);
        }
    }
}

pub fn window_titles(user: &MicUser) -> Vec<String> {
    if !titles_allowed() {
        return Vec::new();
    }
    // Browsers record in a helper process; the windows belong to its parent.
    let mut pids: Vec<i32> = user.pid.map(|p| p as i32).into_iter().collect();
    pids.extend(user.pid.and_then(|p| parent(p as i32)).filter(|p| *p > 1));
    if user.id.starts_with("com.apple.WebKit") {
        pids.extend(pids_named("Safari"));
    }
    pids.into_iter().flat_map(titles_of).collect()
}

fn titles_of(pid: i32) -> Vec<String> {
    // SAFETY: attribute values are checked for their type before use, and items of an array
    // are used only while the array is alive.
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return Vec::new();
        }
        let app = Owned(app);
        AXUIElementSetMessagingTimeout(app.0, 1.0);
        let Some(windows) = attribute(app.0, c"AXWindows") else {
            return Vec::new();
        };
        if CFGetTypeID(windows.0) != CFArrayGetTypeID() {
            return Vec::new();
        }
        (0..CFArrayGetCount(windows.0))
            .filter_map(|i| {
                let title = attribute(CFArrayGetValueAtIndex(windows.0, i), c"AXTitle")?;
                string(title.0).filter(|t| !t.is_empty())
            })
            .collect()
    }
}

/// `element` must be a live AXUIElement.
unsafe fn attribute(element: CFRef, name: &CStr) -> Option<Owned> {
    unsafe {
        let name = CFStringCreateWithCString(null(), name.as_ptr(), UTF8);
        if name.is_null() {
            return None;
        }
        let name = Owned(name);
        let mut value: CFRef = null();
        let status = AXUIElementCopyAttributeValue(element, name.0, &mut value);
        (status == 0 && !value.is_null()).then(|| Owned(value))
    }
}

fn parent(pid: i32) -> Option<i32> {
    // SAFETY: proc_bsdinfo is plain data, and proc_pidinfo writes at most `size` bytes.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        let got = libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        (got == size).then_some(info.pbi_ppid as i32)
    }
}

fn pids_named(name: &str) -> Vec<i32> {
    // SAFETY: the buffers are as large as the sizes passed with them.
    unsafe {
        let count = libc::proc_listallpids(null_mut(), 0).max(0) as usize + 64;
        let mut pids = vec![0i32; count];
        let got =
            libc::proc_listallpids(pids.as_mut_ptr().cast(), (count * size_of::<i32>()) as i32);
        pids.truncate(got.max(0) as usize);
        pids.retain(|pid| {
            let mut buffer = [0u8; 256];
            let len = libc::proc_name(*pid, buffer.as_mut_ptr().cast(), buffer.len() as u32);
            len > 0 && &buffer[..len as usize] == name.as_bytes()
        });
        pids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_processes() {
        let me = std::process::id() as i32;
        assert!(parent(me).is_some_and(|p| p > 0));
        // macOS names only this user's processes, which is all that finding Safari needs.
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap();
        assert!(pids_named(name).contains(&me), "{name}");
    }
}
