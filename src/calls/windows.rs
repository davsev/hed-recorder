//! Windows keeps, per app, when it last used the microphone, for the tray icon and the
//! privacy page. A stop time of zero means the app is using it now.

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows_sys::core::BOOL;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use super::MicUser;

const MICROPHONE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const DESKTOP_APPS: &str = "NonPackaged";

pub fn mic_users() -> anyhow::Result<Vec<MicUser>> {
    // Missing until an app first asks for the microphone.
    let Ok(store) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(MICROPHONE) else {
        return Ok(Vec::new());
    };
    let mut users: Vec<MicUser> = in_use(&store)
        .into_iter()
        .map(|id| MicUser { id, pid: None })
        .collect();
    if let Ok(desktop) = store.open_subkey(DESKTOP_APPS) {
        let running = processes();
        for path in in_use(&desktop) {
            // The key is the program's path with # for \.
            let exe = path.rsplit('#').next().unwrap_or(&path).to_string();
            // An app that crashed stays marked as recording, so it also has to be running.
            if let Some((pid, _)) = running
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(&exe))
            {
                let own = exe.eq_ignore_ascii_case("hed.exe");
                users.push(MicUser {
                    id: exe,
                    pid: Some(if own { std::process::id() } else { *pid }),
                });
            }
        }
    }
    Ok(users)
}

fn in_use(key: &RegKey) -> Vec<String> {
    key.enum_keys()
        .filter_map(Result::ok)
        .filter(|name| {
            key.open_subkey(name).is_ok_and(|app| {
                app.get_value::<u64, _>("LastUsedTimeStart")
                    .is_ok_and(|t| t != 0)
                    && app
                        .get_value::<u64, _>("LastUsedTimeStop")
                        .is_ok_and(|t| t == 0)
            })
        })
        .collect()
}

pub fn window_titles(user: &MicUser) -> Vec<String> {
    let id = user.id.to_lowercase();
    let exe = if id.starts_with("msteams_") {
        "ms-teams.exe"
    } else if id.starts_with("com.tinyspeck.slackdesktop_") {
        "slack.exe"
    } else if id.starts_with("mozilla.firefox_") {
        "firefox.exe"
    } else {
        &id
    };
    let mut search = Search {
        pids: processes()
            .into_iter()
            .filter(|(_, name)| name.eq_ignore_ascii_case(exe))
            .map(|(pid, _)| pid)
            .collect(),
        titles: Vec::new(),
    };
    // SAFETY: `search` outlives the call, which runs the callback before it returns.
    unsafe { EnumWindows(Some(visit), &raw mut search as LPARAM) };
    search.titles
}

struct Search {
    pids: Vec<u32>,
    titles: Vec<String>,
}

unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `Search` that `window_titles` passed.
    unsafe {
        let search = &mut *(data as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if IsWindowVisible(window) != 0 && search.pids.contains(&pid) {
            let mut text = [0u16; 512];
            let len = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
            if len > 0 {
                search
                    .titles
                    .push(String::from_utf16_lossy(&text[..len as usize]));
            }
        }
    }
    1
}

/// Every running process: its id and program name.
fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is checked, and `entry` has the size it declares.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            out.push((
                entry.th32ProcessID,
                String::from_utf16_lossy(&entry.szExeFile[..len]),
            ));
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_processes() {
        assert!(
            processes()
                .iter()
                .any(|(pid, _)| *pid == std::process::id())
        );
    }
}
