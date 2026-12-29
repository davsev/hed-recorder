//! Opens Hed when the person signs in, with what each system already has for that. Only this
//! person's own settings are touched, and turning it off removes them.

use std::path::{Path, PathBuf};

use super::FLAG;

/// Turns it on or off, and follows Hed when it was moved.
pub fn set(on: bool) {
    // A build from source shouldn't open every morning.
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if on && !stays(&exe) {
        return;
    }
    if let Err(e) = platform::set(on.then_some(exe.as_path())) {
        log::warn!("opening at sign-in: {e:#}");
    }
}

/// Whether Hed will still be there next time. macOS runs a download that wasn't moved to
/// Applications from a temporary place, and a disk image goes away.
fn stays(exe: &Path) -> bool {
    !exe.starts_with("/Volumes")
        && !exe
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// Writes `text` unless the file already says so; `None` removes the file.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn put(path: &Path, text: Option<String>) -> anyhow::Result<()> {
    match text {
        Some(text) if std::fs::read_to_string(path).is_ok_and(|old| old == text) => {}
        Some(text) => {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, text)?;
        }
        None if path.exists() => std::fs::remove_file(path)?,
        None => {}
    }
    Ok(())
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn home() -> anyhow::Result<PathBuf> {
    directories::BaseDirs::new()
        .map(|d| d.home_dir().to_path_buf())
        .ok_or_else(|| anyhow::anyhow!("no home folder"))
}

/// A launch agent that opens the app the way Finder does, so macOS treats it as Hed.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn launch_agent(app: &Path) -> String {
    let app = app.to_string_lossy();
    let app = app
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>app.hed.Hed</string>
  <key>AssociatedBundleIdentifiers</key><string>app.hed.Hed</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/open</string>
    <string>-gj</string>
    <string>{app}</string>
    <string>--args</string>
    <string>{FLAG}</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#
    )
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_entry(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    let exe = exe
        .replace('\\', "\\\\\\\\")
        .replace('"', "\\\\\"")
        .replace('$', "\\\\$")
        .replace('`', "\\\\`")
        .replace('%', "%%");
    format!(
        "[Desktop Entry]\nType=Application\nName=Hed\nExec=\"{exe}\" {FLAG}\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    pub fn set(exe: Option<&Path>) -> anyhow::Result<()> {
        let path = home()?.join("Library/LaunchAgents/app.hed.Hed.plist");
        // Hed.app/Contents/MacOS/hed; outside an app bundle there is nothing to open.
        let app = match exe {
            Some(exe) => match exe
                .ancestors()
                .nth(3)
                .filter(|a| a.extension().is_some_and(|e| e == "app"))
            {
                Some(app) => Some(app),
                None => return Ok(()),
            },
            None => None,
        };
        put(&path, app.map(launch_agent))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;

    pub fn set(exe: Option<&Path>) -> anyhow::Result<()> {
        let config = directories::BaseDirs::new().map_or_else(
            || home().map(|h| h.join(".config")),
            |d| Ok(d.config_dir().to_path_buf()),
        )?;
        put(
            &config.join("autostart/hed.desktop"),
            exe.map(desktop_entry),
        )
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::*;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub fn set(exe: Option<&Path>) -> anyhow::Result<()> {
        let (run, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        match exe {
            Some(exe) => run.set_value("Hed", &format!("\"{}\" {FLAG}", exe.display()))?,
            None => match run.delete_value("Hed") {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    pub fn set(_: Option<&super::Path>) -> anyhow::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lasting_place_opens_at_sign_in() {
        assert!(stays(Path::new("/Applications/Hed.app/Contents/MacOS/hed")));
        assert!(!stays(Path::new("/Volumes/Hed/Hed.app/Contents/MacOS/hed")));
        assert!(!stays(Path::new(
            "/private/var/folders/x/T/AppTranslocation/1/d/Hed.app/Contents/MacOS/hed"
        )));
    }

    #[test]
    fn files_are_written_once_and_removed() {
        let path = std::env::temp_dir().join(format!("hed-login-{}/x/a.plist", std::process::id()));
        let agent = launch_agent(Path::new("/Applications/A & B/Hed.app"));
        assert!(agent.contains("<string>/Applications/A &amp; B/Hed.app</string>"));
        put(&path, Some(agent.clone())).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), agent);
        put(&path, None).unwrap();
        put(&path, None).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(path.ancestors().nth(2).unwrap()).unwrap();
    }
}
