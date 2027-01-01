//! Command line: `hed transcribe <audio.wav>` and `hed notes <meeting folder>`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, anyhow, bail};

use crate::audio::{RATE, Resampler};
use crate::llm::{self, LlmConfig};
use crate::models;
use crate::settings::Settings;
use crate::store::{self, Meeting};
use crate::transcribe;

const USAGE: &str = "Usage:
  hed                                   open the app
  hed transcribe <file.wav> [--model <name or path>] [--language <code, or candidates like he,en>]
  hed notes <meeting folder>            write AI notes for a recorded meeting
  hed list                              list saved meetings
  hed detect                            show which apps use the microphone, and any call
  hed quit                              close the Hed that is running";

pub fn run(args: &[String]) -> anyhow::Result<()> {
    let settings = Settings::load();
    match args[0].as_str() {
        "transcribe" => {
            let file = args.get(1).ok_or_else(|| anyhow!("{USAGE}"))?;
            let model = flag(args, "--model").unwrap_or_else(|| settings.whisper_model.clone());
            let language = flag(args, "--language").unwrap_or_else(|| settings.language.clone());
            let path = if Path::new(&model).exists() {
                PathBuf::from(&model)
            } else {
                models::path(&model)
            };
            if !path.exists() {
                bail!(
                    "The {model} model isn't downloaded; open the app's Settings to download it, or pass --model <file>"
                );
            }
            let ctx = transcribe::load(&path)?;
            let samples = read_wav(Path::new(file))?;
            let language = transcribe::pick_language(&ctx, &samples, &language)?;
            eprintln!("Language: {language}");
            let hinted = path.file_name() != models::path(models::HEBREW).file_name();
            let words = &settings.dictionary;
            for (t0, t1, text) in
                transcribe::run(&ctx, &samples, &language, false, words, hinted)?
            {
                println!("[{} → {}] {text}", store::fmt_ms(t0), store::fmt_ms(t1));
            }
            Ok(())
        }
        "notes" => {
            let dir = PathBuf::from(args.get(1).ok_or_else(|| anyhow!("{USAGE}"))?);
            let id = dir
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow!("not a meeting folder"))?
                .to_string();
            let root = dir.parent().unwrap_or(Path::new(".")).to_path_buf();
            let mut meeting = Meeting::load(&root, &id).context("reading meeting.json")?;
            let notes = llm::enhance(&LlmConfig::from(&settings), &meeting, &settings.dictionary)?;
            println!("{notes}");
            meeting.enhanced = Some(notes);
            meeting.save(&root)
        }
        "list" => {
            for m in store::list(&settings.meetings_dir()) {
                println!("{}  {}  ({} segments)", m.id, m.title, m.transcript.len());
            }
            Ok(())
        }
        "detect" => {
            print!("{}", crate::calls::report()?);
            Ok(())
        }
        "quit" => {
            crate::background::tell_running(true);
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command `{other}`\n{USAGE}"),
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// Reads any PCM or float WAV and converts it to 16 kHz mono.
fn read_wav(path: &Path) -> anyhow::Result<Vec<f32>> {
    let mut reader =
        hound::WavReader::open(path).with_context(|| format!("opening {}", path.display()))?;
    let spec = reader.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<_, _>>()?
        }
    };
    let ch = spec.channels.max(1) as usize;
    let mono: Vec<f32> = raw
        .chunks(ch)
        .map(|f| f.iter().sum::<f32>() / f.len() as f32)
        .collect();
    if spec.sample_rate == RATE {
        return Ok(mono);
    }
    let mut out = Vec::with_capacity(mono.len());
    Resampler::new(spec.sample_rate, RATE).process(&mono, &mut out);
    Ok(out)
}
