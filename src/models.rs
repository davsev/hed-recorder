//! Whisper model files: which exist, where they live, and downloading them.

use std::io::{Read, Write};
use std::path::PathBuf;

use crate::bus::{AppEvent, Bus};
use crate::settings::models_dir;

/// (name, size on disk, what it's good for in English and Hebrew)
pub const MODELS: &[(&str, &str, &str, &str)] = &[
    ("tiny", "75 MB", "Fastest, rough", "הכי מהיר, גס"),
    ("base", "142 MB", "Fast, OK", "מהיר, סביר"),
    ("small", "466 MB", "Good balance (recommended)", "איזון טוב (מומלץ)"),
    ("medium", "1.5 GB", "Better, slower", "טוב יותר, איטי יותר"),
    ("large-v3-turbo", "1.6 GB", "Best, needs a fast computer", "הכי מדויק, דורש מחשב מהיר"),
    ("base.en", "142 MB", "English only, fast", "אנגלית בלבד, מהיר"),
    ("small.en", "466 MB", "English only, good", "אנגלית בלבד, טוב"),
];

/// ivrit.ai's Whisper large-v3-turbo, fine-tuned on Hebrew (Apache-2.0).
pub const HEBREW: &str = "ivrit-large-v3-turbo";
pub const HEBREW_SIZE: &str = "1.6 GB";

pub fn path(name: &str) -> PathBuf {
    models_dir().join(format!("ggml-{name}.bin"))
}

pub fn is_downloaded(name: &str) -> bool {
    path(name)
        .metadata()
        .map(|m| m.len() > 1_000_000)
        .unwrap_or(false)
}

fn url(name: &str) -> String {
    if name == HEBREW {
        return "https://huggingface.co/ivrit-ai/whisper-large-v3-turbo-ggml/resolve/main/ggml-model.bin".into();
    }
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin")
}

/// Downloads a model in the background, reporting progress on the bus.
pub fn download(name: String, bus: Bus) {
    std::thread::spawn(move || {
        if let Err(e) = download_blocking(&name, &bus) {
            bus.send(AppEvent::Error(crate::tr!(
                "Downloading the {name} model failed: {e}",
                "הורדת המודל {name} נכשלה: {e}"
            )));
        } else {
            bus.send(AppEvent::ModelReady(name));
        }
    });
}

fn download_blocking(name: &str, bus: &Bus) -> anyhow::Result<()> {
    let dest = path(name);
    std::fs::create_dir_all(dest.parent().unwrap_or(&models_dir()))?;
    let part = dest.with_extension("part");
    let mut resp = ureq::get(&url(name)).call()?;
    let total = resp.body().content_length();
    let mut reader = resp.body_mut().as_reader();
    let mut file = std::fs::File::create(&part)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    let mut last_report = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        if done - last_report > 2_000_000 {
            last_report = done;
            bus.send(AppEvent::ModelProgress {
                name: name.to_string(),
                done,
                total,
            });
        }
    }
    file.flush()?;
    drop(file);
    if let Some(total) = total {
        anyhow::ensure!(
            done == total,
            "the download stopped early ({done} of {total} bytes)"
        );
    }
    std::fs::rename(&part, &dest)?;
    Ok(())
}
