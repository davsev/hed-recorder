//! A meeting being recorded: captures, WAV files, and pieces sent to the transcriber.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::audio::{self, Capture, Chunker, RATE};
use crate::settings::Settings;
use crate::store::Speaker;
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
}

/// Sends a meeting's saved audio for transcription again. Returns how many pieces were sent.
pub fn retranscribe(
    dir: &Path,
    meeting_id: &str,
    transcriber: &Transcriber,
) -> anyhow::Result<usize> {
    let mut sent = 0;
    for (file, speaker) in [(MIC_WAV, Speaker::Me), (SYSTEM_WAV, Speaker::Them)] {
        let path = dir.join(file);
        if !path.exists() {
            continue;
        }
        let mut reader = hound::WavReader::open(&path)?;
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .filter_map(Result::ok)
            .map(|s| s as f32 / i16::MAX as f32)
            .collect();
        let mut chunker = Chunker::new(MIN, MAX);
        let mut chunks = chunker.push(&samples);
        chunks.extend(chunker.flush());
        for chunk in chunks {
            transcriber.submit(MeetingJob {
                meeting_id: meeting_id.to_string(),
                speaker,
                start: chunk.start,
                samples: chunk.samples,
            });
            sent += 1;
        }
    }
    anyhow::ensure!(
        sent > 0 || dir.join(MIC_WAV).exists(),
        "This meeting has no saved audio"
    );
    Ok(sent)
}
