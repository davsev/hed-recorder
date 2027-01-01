//! A meeting being recorded: captures, WAV files, and pieces sent to the transcriber.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::{self, Capture, Chunker, RATE};
use crate::settings::Settings;
use crate::store::{Meeting, Speaker};
use crate::transcribe::{MeetingJob, Transcriber};

pub const MIC_WAV: &str = "mic.wav";
pub const SYSTEM_WAV: &str = "system.wav";

/// Seconds: a piece is sent at the first pause after `MIN`, and never grows past `MAX`.
const MIN: f32 = 6.0;
const MAX: f32 = 25.0;

pub struct Session {
    pub meeting_id: String,
    pub started: Instant,
    pub mic_name: String,
    pub system_name: Option<String>,
    mic_level: Arc<AtomicU32>,
    system_level: Option<Arc<AtomicU32>>,
    captures: Vec<Capture>,
    stop: Arc<AtomicBool>,
    pump: Option<JoinHandle<()>>,
}

struct Source {
    speaker: Speaker,
    buffer: Arc<Mutex<Vec<f32>>>,
    wav: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    chunker: Chunker,
    total: u64,
}

fn wav_writer(path: &Path) -> anyhow::Result<hound::WavWriter<std::io::BufWriter<std::fs::File>>> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    Ok(hound::WavWriter::create(path, spec)?)
}

impl Session {
    /// Starts recording. A missing computer-audio source is reported in `warning`, and the
    /// microphone records alone.
    pub fn start(
        settings: &Settings,
        meeting_id: String,
        dir: PathBuf,
        transcriber: Transcriber,
    ) -> anyhow::Result<(Self, Option<String>)> {
        std::fs::create_dir_all(&dir)?;
        let mic = audio::open_mic(settings.mic_device.as_deref())?;
        let (system, warning) = match audio::open_system(&settings.system_audio) {
            Ok(s) => (s, None),
            Err(e) => (None, Some(crate::tr!("Recording your microphone only: {e:#}", "רק המיקרופון מוקלט: {e:#}"))),
        };
        let mut sources = vec![Source {
            speaker: Speaker::Me,
            buffer: mic.buffer.clone(),
            wav: wav_writer(&dir.join(MIC_WAV))?,
            chunker: Chunker::new(MIN, MAX),
            total: 0,
        }];
        if let Some(sys) = &system {
            sources.push(Source {
                speaker: Speaker::Them,
                buffer: sys.buffer.clone(),
                wav: wav_writer(&dir.join(SYSTEM_WAV))?,
                chunker: Chunker::new(MIN, MAX),
                total: 0,
            });
        }
        let stop = Arc::new(AtomicBool::new(false));
        let pump = {
            let stop = stop.clone();
            let id = meeting_id.clone();
            std::thread::Builder::new()
                .name("recorder".into())
                .spawn(move || pump(sources, stop, id, transcriber))?
        };
        let session = Self {
            meeting_id,
            started: Instant::now(),
            mic_name: mic.device_name.clone(),
            system_name: system.as_ref().map(|s| s.device_name.clone()),
            mic_level: mic.level_handle(),
            system_level: system.as_ref().map(|s| s.level_handle()),
            captures: std::iter::once(mic).chain(system).collect(),
            stop,
            pump: Some(pump),
        };
        Ok((session, warning))
    }

    pub fn levels(&self) -> (f32, Option<f32>) {
        let get = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
        (get(&self.mic_level), self.system_level.as_deref().map(get))
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Stops recording, sends the last piece for transcription and closes the files.
    pub fn stop(mut self) {
        self.captures.clear();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.pump.take() {
            let _ = p.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.captures.clear();
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.pump.take() {
            let _ = p.join();
        }
    }
}

/// Half a second: a source this far behind with nothing new is stalled (Windows sends no
/// computer audio while nothing plays), so it gets silence to keep both on one clock.
const LAG: u64 = RATE as u64 / 2;

fn pump(
    mut sources: Vec<Source>,
    stop: Arc<AtomicBool>,
    meeting_id: String,
    transcriber: Transcriber,
) {
    let mut flushed = Instant::now();
    loop {
        let stopping = stop.load(Ordering::Relaxed);
        let mut fresh: Vec<Vec<f32>> = sources
            .iter()
            .map(|s| {
                s.buffer
                    .lock()
                    .map(|mut b| std::mem::take(&mut *b))
                    .unwrap_or_default()
            })
            .collect();
        let ahead = sources
            .iter()
            .zip(&fresh)
            .map(|(s, f)| s.total + f.len() as u64)
            .max()
            .unwrap_or(0);
        for (src, new) in sources.iter_mut().zip(fresh.iter_mut()) {
            let after = src.total + new.len() as u64;
            if new.is_empty() && ahead > after + LAG {
                new.resize((ahead - after) as usize, 0.0);
            }
            for &s in new.iter() {
                let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                if src.wav.write_sample(v).is_err() {
                    break;
                }
            }
            src.total += new.len() as u64;
            for chunk in src.chunker.push(new) {
                transcriber.submit(MeetingJob {
                    meeting_id: meeting_id.clone(),
                    speaker: src.speaker,
                    start: chunk.start,
                    samples: chunk.samples,
                });
            }
        }
        if stopping {
            break;
        }
        // Keeps the files readable if Hed is killed: the length is in their header.
        if flushed.elapsed() > Duration::from_secs(5) {
            flushed = Instant::now();
            for src in &mut sources {
                if let Err(e) = src.wav.flush() {
                    log::warn!("saving the recording: {e}");
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    for mut src in sources {
        if let Some(chunk) = src.chunker.flush() {
            transcriber.submit(MeetingJob {
                meeting_id: meeting_id.clone(),
                speaker: src.speaker,
                start: chunk.start,
                samples: chunk.samples,
            });
        }
        if let Err(e) = src.wav.finalize() {
            log::warn!("closing the recording: {e}");
        }
    }
    transcriber.end(&meeting_id);
}

/// The audio files a meeting has.
pub fn audio_files(dir: &Path) -> Vec<PathBuf> {
    [MIC_WAV, SYSTEM_WAV]
        .map(|f| dir.join(f))
        .into_iter()
        .filter(|p| p.exists())
        .collect()
}

pub fn delete_audio(dir: &Path) -> std::io::Result<()> {
    audio_files(dir).iter().try_for_each(std::fs::remove_file)
}

/// Saves a meeting whose audio was transcribed, then deletes the audio. It stays when a piece
/// failed or no words came out, because then it's the only record of the meeting. Returns
/// whether it was deleted.
pub fn finish(m: &mut Meeting, root: &Path, complete: bool) -> anyhow::Result<bool> {
    m.transcribed = complete;
    m.save(root)?;
    if !m.drop_audio || !complete || m.transcript.is_empty() {
        return Ok(false);
    }
    let dir = m.dir(root);
    // The transcript has to be on the disk itself before the audio goes.
    std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("meeting.json"))?
        .sync_all()?;
    delete_audio(&dir)?;
    Ok(true)
}

/// Sends a meeting's saved audio for transcription again. Returns how many pieces were sent.
pub fn retranscribe(
    dir: &Path,
    meeting_id: &str,
    transcriber: &Transcriber,
) -> anyhow::Result<usize> {
    let mut pieces = Vec::new();
    for (file, speaker) in [(MIC_WAV, Speaker::Me), (SYSTEM_WAV, Speaker::Them)] {
        let path = dir.join(file);
        if !path.exists() {
            continue;
        }
        let mut reader = hound::WavReader::open(&path)?;
        let samples = reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / i16::MAX as f32))
            .collect::<Result<Vec<f32>, _>>()?;
        let mut chunker = Chunker::new(MIN, MAX);
        let mut chunks = chunker.push(&samples);
        chunks.extend(chunker.flush());
        pieces.extend(chunks.into_iter().map(|chunk| MeetingJob {
            meeting_id: meeting_id.to_string(),
            speaker,
            start: chunk.start,
            samples: chunk.samples,
        }));
    }
    anyhow::ensure!(
        !pieces.is_empty(),
        if audio_files(dir).is_empty() {
            crate::lang::t("This meeting has no saved audio", "לפגישה הזו אין הקלטה שמורה")
        } else {
            crate::lang::t("No speech was found in the audio", "לא נמצא דיבור בהקלטה")
        }
    );
    let sent = pieces.len();
    for piece in pieces {
        transcriber.submit(piece);
    }
    transcriber.end(meeting_id);
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::{AppEvent, Bus};
    use crate::store::Segment;
    use crate::transcribe::ModelChoice;

    fn recorded(name: &str) -> (PathBuf, Meeting) {
        let root = std::env::temp_dir().join(format!("hed-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let m = Meeting::new();
        m.save(&root).unwrap();
        for file in [MIC_WAV, SYSTEM_WAV] {
            let mut wav = wav_writer(&m.dir(&root).join(file)).unwrap();
            for i in 0..RATE * 8 {
                wav.write_sample(((i % 100) * 100) as i16).unwrap();
            }
            wav.finalize().unwrap();
        }
        (root, m)
    }

    fn say(m: &mut Meeting) {
        m.add_segment(Segment {
            start_ms: 0,
            end_ms: 1000,
            speaker: Speaker::Me,
            text: "hello".into(),
        });
    }

    #[test]
    fn audio_goes_only_once_a_whole_transcript_is_saved() {
        let (root, mut m) = recorded("finish");
        let audio = |m: &Meeting| audio_files(&m.dir(&root)).len();

        // Nothing was heard.
        assert!(!finish(&mut m, &root, true).unwrap());
        assert_eq!(audio(&m), 2);
        // Part of it failed.
        say(&mut m);
        assert!(!finish(&mut m, &root, false).unwrap());
        assert_eq!(audio(&m), 2);

        assert!(finish(&mut m, &root, true).unwrap());
        assert_eq!(audio(&m), 0);
        let saved = &crate::store::list(&root)[0];
        assert_eq!(saved.transcript.len(), 1);
        assert!(saved.transcribed);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn meetings_from_older_versions_keep_their_audio() {
        let (root, m) = recorded("older");
        let path = m.dir(&root).join("meeting.json");
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("drop_audio");
        json.as_object_mut().unwrap().remove("transcribed");
        std::fs::write(&path, json.to_string()).unwrap();

        let mut m = crate::store::list(&root).remove(0);
        say(&mut m);
        assert!(!finish(&mut m, &root, true).unwrap());
        assert_eq!(audio_files(&m.dir(&root)).len(), 2);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_missing_speech_model_is_reported_as_incomplete() {
        let (root, m) = recorded("no-model");
        let (tx, rx) = std::sync::mpsc::channel();
        let choice = ModelChoice {
            path: root.join("none.bin"),
            language: "en".into(),
            hebrew_path: None,
            dictionary: Vec::new(),
        };
        let transcriber = Transcriber::start(choice, Bus::new(tx, egui::Context::default()));
        assert!(retranscribe(&m.dir(&root), &m.id, &transcriber).unwrap() >= 2);
        let complete = loop {
            match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                AppEvent::Transcribed { complete, .. } => break complete,
                _ => continue,
            }
        };
        assert!(!complete);
        std::fs::remove_dir_all(&root).ok();
    }
}
