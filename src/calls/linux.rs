//! PulseAudio and PipeWire: `pactl` lists the programs that are recording.

use std::process::Command;

use anyhow::Context as _;

use super::MicUser;

pub fn mic_users() -> anyhow::Result<Vec<MicUser>> {
    let out = Command::new("pactl")
        .args(["list", "source-outputs"])
        .env("LC_ALL", "C")
        .output()
        .context(crate::lang::t(
            "Noticing calls needs pactl (package pulseaudio-utils)",
            "כדי לזהות שיחות צריך את pactl (החבילה pulseaudio-utils)",
        ))?;
    anyhow::ensure!(
        out.status.success(),
        "pactl: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

/// Wayland has no way to read other programs' titles, so browsers stay unnamed.
pub fn window_titles(_: &MicUser) -> Vec<String> {
    Vec::new()
}

fn parse(text: &str) -> Vec<MicUser> {
    text.split("Source Output #")
        .skip(1)
        .filter_map(|block| {
            let prop = |key: &str| {
                block.lines().find_map(|l| {
                    let v = l.trim().strip_prefix(key)?.trim_start().strip_prefix('=')?;
                    Some(v.trim().trim_matches('"').to_string())
                })
            };
            Some(MicUser {
                id: prop("application.process.binary").or_else(|| prop("application.name"))?,
                pid: prop("application.process.id").and_then(|p| p.parse().ok()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pactl() {
        let text = "Source Output #7\n\tDriver: protocol-native.c\n\tCorked: no\n\tProperties:\n\t\tmedia.name = \"RecordStream\"\n\t\tapplication.name = \"Chromium input\"\n\t\tapplication.process.id = \"4242\"\n\t\tapplication.process.binary = \"chrome\"\n\nSource Output #9\n\tProperties:\n\t\tapplication.name = \"ZOOM VoiceEngine\"\n";
        assert_eq!(
            parse(text),
            [
                MicUser {
                    id: "chrome".into(),
                    pid: Some(4242)
                },
                MicUser {
                    id: "ZOOM VoiceEngine".into(),
                    pid: None
                },
            ]
        );
        assert!(parse("").is_empty());
    }
}
