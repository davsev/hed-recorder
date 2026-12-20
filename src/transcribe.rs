//! Local speech-to-text with whisper.cpp, on one background thread.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::anyhow;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::audio::RATE;
use crate::bus::{AppEvent, Bus};
use crate::store::{Segment, Speaker};

pub struct MeetingJob {
    pub meeting_id: String,
    pub speaker: Speaker,
    /// Where the audio starts, in samples since the recording began.
    pub start: u64,
    pub samples: Vec<f32>,
}

pub struct DictationJob {
    pub samples: Vec<f32>,
    pub reply: Sender<anyhow::Result<String>>,
}

/// Which model and language to use; read before each job so Settings changes apply at once.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub path: PathBuf,
    pub language: String,
}

#[derive(Clone)]
pub struct Transcriber {
    meeting_tx: Sender<MeetingJob>,
    dictation_tx: Sender<DictationJob>,
    pending: Arc<AtomicUsize>,
    choice: Arc<Mutex<ModelChoice>>,
}

impl Transcriber {
    pub fn start(choice: ModelChoice, bus: Bus) -> Self {
        let (meeting_tx, meeting_rx) = channel();
        let (dictation_tx, dictation_rx) = channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let choice = Arc::new(Mutex::new(choice));
        let worker = Worker {
            bus,
            pending: pending.clone(),
            choice: choice.clone(),
            loaded: None,
            warned_missing: false,
        };
        std::thread::Builder::new()
            .name("whisper".into())
            .spawn(move || worker.run(meeting_rx, dictation_rx))
            .expect("start the transcription thread");
        Self {
            meeting_tx,
            dictation_tx,
            pending,
            choice,
        }
    }

    pub fn set_choice(&self, choice: ModelChoice) {
        if let Ok(mut c) = self.choice.lock() {
            *c = choice;
        }
    }

    pub fn submit(&self, job: MeetingJob) {
        self.pending.fetch_add(1, Ordering::Relaxed);
        if self.meeting_tx.send(job).is_err() {
            self.pending.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Transcribes dictation ahead of any meeting audio and waits for the text.
    pub fn dictate(&self, samples: Vec<f32>) -> anyhow::Result<String> {
        let (reply, rx) = channel();
        self.dictation_tx
            .send(DictationJob { samples, reply })
            .map_err(|_| anyhow!("The transcription thread stopped"))?;
        rx.recv()
            .map_err(|_| anyhow!("The transcription thread stopped"))?
    }

    /// Pieces of meeting audio still waiting to be transcribed.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::Relaxed)
    }
}

struct Worker {
    bus: Bus,
    pending: Arc<AtomicUsize>,
    choice: Arc<Mutex<ModelChoice>>,
    loaded: Option<(ModelChoice, WhisperContext)>,
    warned_missing: bool,
}

impl Worker {
    fn run(mut self, meetings: Receiver<MeetingJob>, dictation: Receiver<DictationJob>) {
        loop {
            if let Ok(job) = dictation.try_recv() {
                let result = self.transcribe(&job.samples, true).map(|segs| {
                    segs.into_iter()
                        .map(|(_, _, t)| t)
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                let _ = job.reply.send(result);
                continue;
            }
            match meetings.recv_timeout(Duration::from_millis(40)) {
                Ok(job) => {
                    self.meeting(job);
                    self.pending.fetch_sub(1, Ordering::Relaxed);
                    if self.pending.load(Ordering::Relaxed) == 0 {
                        self.bus
                            .send(AppEvent::Status("Transcript up to date".into()));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    if dictation.try_recv().is_err() {
                        // Both senders live in the same Transcriber; when meetings is gone so is dictation.
                        return;
                    }
                }
            }
        }
    }

    fn meeting(&mut self, job: MeetingJob) {
        match self.transcribe(&job.samples, false) {
            Ok(segs) => {
                let base = job.start * 1000 / RATE as u64;
                for (t0, t1, text) in segs {
                    self.bus.send(AppEvent::Segment {
                        meeting_id: job.meeting_id.clone(),
                        segment: Segment {
                            start_ms: base + t0,
                            end_ms: base + t1,
                            speaker: job.speaker,
                            text,
                        },
                    });
                }
            }
            Err(e) => {
                if !self.warned_missing {
                    self.warned_missing = true;
                    self.bus.send(AppEvent::Error(format!(
                        "{e}. The audio is saved: use \"Transcribe again\" once it's fixed."
                    )));
                }
            }
        }
    }

    fn context(&mut self) -> anyhow::Result<(&WhisperContext, String)> {
        let choice = self
            .choice
            .lock()
            .map(|c| c.clone())
            .map_err(|_| anyhow!("settings lock"))?;
        let stale = self
            .loaded
            .as_ref()
            .map(|(c, _)| c.path != choice.path)
            .unwrap_or(true);
        if stale {
            self.loaded = None;
            if !choice.path.exists() {
                return Err(anyhow!(
                    "The speech model isn't downloaded yet (Settings > Transcription)"
                ));
            }
            self.bus
                .send(AppEvent::Status("Loading the speech model…".into()));
            let path = choice.path.to_string_lossy().to_string();
            let ctx = WhisperContext::new_with_params(&path, WhisperContextParameters::default())
                .map_err(|e| anyhow!("Can't load the speech model: {e}"))?;
            self.warned_missing = false;
            self.loaded = Some((choice.clone(), ctx));
        } else if let Some((c, _)) = self.loaded.as_mut() {
            c.language = choice.language;
        }
        let (c, ctx) = self.loaded.as_ref().expect("just loaded");
        Ok((ctx, c.language.clone()))
    }

    /// Returns (start ms, end ms, text) for each spoken segment.
    fn transcribe(
        &mut self,
        samples: &[f32],
        dictation: bool,
    ) -> anyhow::Result<Vec<(u64, u64, String)>> {
        let (ctx, language) = self.context()?;
        run(ctx, samples, &language, dictation)
    }
}

/// Runs Whisper on 16 kHz mono audio. Returns (start ms, end ms, text) for each spoken segment.
pub fn run(
    ctx: &WhisperContext,
    samples: &[f32],
    language: &str,
    single_segment: bool,
) -> anyhow::Result<Vec<(u64, u64, String)>> {
    let mut state = ctx.create_state().map_err(|e| anyhow!("whisper: {e}"))?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let lang = if language.is_empty() {
        "auto"
    } else {
        language
    };
    params.set_language(Some(lang));
    params.set_n_threads(threads());
    params.set_no_context(true);
    params.set_suppress_blank(true);
    params.set_single_segment(single_segment);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    // Whisper needs at least one second; pad short audio with silence.
    let min = RATE as usize + RATE as usize / 4;
    let padded;
    let audio = if samples.len() < min {
        let mut p = samples.to_vec();
        p.resize(min, 0.0);
        padded = p;
        &padded[..]
    } else {
        samples
    };
    state
        .full(params, audio)
        .map_err(|e| anyhow!("whisper: {e}"))?;
    let mut out = Vec::new();
    for seg in state.as_iter() {
        let text = seg
            .to_str_lossy()
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        if is_noise(&text) || seg.no_speech_probability() > 0.8 {
            continue;
        }
        // Timestamps are in hundredths of a second.
        let t0 = seg.start_timestamp().max(0) as u64 * 10;
        let t1 = seg.end_timestamp().max(0) as u64 * 10;
        out.push((t0, t1, text));
    }
    Ok(out)
}

/// Loads a model file for one-off use (the command line).
pub fn load(path: &std::path::Path) -> anyhow::Result<WhisperContext> {
    WhisperContext::new_with_params(path, WhisperContextParameters::default())
        .map_err(|e| anyhow!("Can't load the speech model {}: {e}", path.display()))
}

fn threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8) as i32)
        .unwrap_or(4)
}

/// Whisper labels silence and noise like "[BLANK_AUDIO]" or "(music)"; those aren't speech.
pub fn is_noise(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let bracketed = (t.starts_with('[') && t.ends_with(']'))
        || (t.starts_with('(') && t.ends_with(')'))
        || (t.starts_with('*') && t.ends_with('*'));
    bracketed || t.chars().all(|c| !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::is_noise;

    #[test]
    fn noise_labels_are_not_speech() {
        assert!(is_noise("[BLANK_AUDIO]"));
        assert!(is_noise(" (music) "));
        assert!(is_noise("..."));
        assert!(!is_noise("Let's ship it (finally)."));
    }
}
