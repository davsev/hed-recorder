//! Local speech-to-text with whisper.cpp, on one background thread.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::anyhow;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::audio::RATE;
use crate::bus::{AppEvent, Bus};
use crate::dictionary::{self, Entry};
use crate::store::{Segment, Speaker};

pub struct MeetingJob {
    pub meeting_id: String,
    pub speaker: Speaker,
    /// Where the audio starts, in samples since the recording began.
    pub start: u64,
    pub samples: Vec<f32>,
}

enum MeetingWork {
    Piece(MeetingJob),
    /// No more pieces of this meeting are coming.
    End(String),
}

pub struct DictationJob {
    pub samples: Vec<f32>,
    pub reply: Sender<anyhow::Result<String>>,
}

/// Which model and language to use; read before each job so Settings changes apply at once.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub path: PathBuf,
    /// A language code, `auto`, or candidates such as `he,en` (see [`pick_language`]).
    pub language: String,
    /// A Hebrew model to use for audio in Hebrew, when one is set up.
    pub hebrew_path: Option<PathBuf>,
    pub dictionary: Vec<Entry>,
}

/// After this many pieces of a meeting, its language stops being detected afresh.
const LOCK_AFTER: u32 = 3;

#[derive(Clone)]
pub struct Transcriber {
    meeting_tx: Sender<MeetingWork>,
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
            main: None,
            hebrew: None,
            votes: HashMap::new(),
            failed: HashSet::new(),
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
        self.send(MeetingWork::Piece(job));
    }

    /// Call after a meeting's last piece: `AppEvent::Transcribed` follows once they're done.
    pub fn end(&self, meeting_id: &str) {
        self.send(MeetingWork::End(meeting_id.to_string()));
    }

    fn send(&self, work: MeetingWork) {
        self.pending.fetch_add(1, Ordering::Relaxed);
        if self.meeting_tx.send(work).is_err() {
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
        self.pending.load(Ordering::Acquire)
    }
}

struct Worker {
    bus: Bus,
    pending: Arc<AtomicUsize>,
    choice: Arc<Mutex<ModelChoice>>,
    main: Option<(PathBuf, WhisperContext)>,
    hebrew: Option<(PathBuf, WhisperContext)>,
    /// For each meeting with candidate languages: summed probabilities and how many pieces.
    votes: HashMap<String, (Vec<f32>, u32)>,
    /// Meetings with a piece that couldn't be transcribed.
    failed: HashSet<String>,
    warned_missing: bool,
}

impl Worker {
    fn run(mut self, meetings: Receiver<MeetingWork>, dictation: Receiver<DictationJob>) {
        loop {
            if let Ok(job) = dictation.try_recv() {
                let result = self.transcribe(&job.samples, true, None).map(|segs| {
                    segs.into_iter()
                        .map(|(_, _, t)| t)
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                let _ = job.reply.send(result);
                continue;
            }
            match meetings.recv_timeout(Duration::from_millis(40)) {
                Ok(work) => {
                    match work {
                        MeetingWork::Piece(job) => self.meeting(job),
                        MeetingWork::End(meeting_id) => {
                            self.votes.remove(&meeting_id);
                            let complete = !self.failed.remove(&meeting_id);
                            self.bus.send(AppEvent::Transcribed { meeting_id, complete });
                        }
                    }
                    // Whoever sees the lower count also finds the text already sent.
                    self.pending.fetch_sub(1, Ordering::Release);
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
        match self.transcribe(&job.samples, false, Some(&job.meeting_id)) {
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
                log::warn!("transcribing a piece of {}: {e:#}", job.meeting_id);
                self.failed.insert(job.meeting_id);
                if !self.warned_missing {
                    self.warned_missing = true;
                    self.bus.send(AppEvent::Error(crate::tr!(
                        "{e}. The audio is saved: use \"Transcribe again\" once it's fixed.",
                        "{e}. ההקלטה נשמרה: אפשר ללחוץ על \"תמלול מחדש\" אחרי שהבעיה תיפתר."
                    )));
                }
            }
        }
    }

    /// Returns (start ms, end ms, text) for each spoken segment.
    fn transcribe(
        &mut self,
        samples: &[f32],
        dictation: bool,
        meeting: Option<&str>,
    ) -> anyhow::Result<Vec<(u64, u64, String)>> {
        let choice = self
            .choice
            .lock()
            .map(|c| c.clone())
            .map_err(|_| anyhow!("settings lock"))?;
        let before = self.main.is_some();
        ensure(&mut self.main, &choice.path, &self.bus)?;
        if !before {
            self.warned_missing = false;
        }
        let language = self.language(&choice, samples, meeting)?;
        if language == "he"
            && let Some(path) = &choice.hebrew_path
        {
            let ctx = ensure(&mut self.hebrew, path, &self.bus)?;
            return run(ctx, samples, "he", dictation, &choice.dictionary, false);
        }
        let (_, main) = self.main.as_ref().ok_or_else(|| anyhow!(crate::lang::t("The speech model isn't loaded", "מודל התמלול לא נטען")))?;
        run(main, samples, &language, dictation, &choice.dictionary, true)
    }

    /// The language to transcribe in: the setting itself, or for candidates such as
    /// `he,en` the likeliest of them, settled per meeting after a few pieces.
    fn language(
        &mut self,
        choice: &ModelChoice,
        samples: &[f32],
        meeting: Option<&str>,
    ) -> anyhow::Result<String> {
        let candidates: Vec<&str> = choice.language.split(',').map(str::trim).filter(|c| !c.is_empty()).collect();
        if candidates.len() < 2 {
            return Ok(choice.language.clone());
        }
        let Some((_, ctx)) = &self.main else {
            return Ok(candidates[0].to_string());
        };
        if !ctx.is_multilingual() {
            let english = candidates.iter().find(|c| **c == "en").unwrap_or(&candidates[0]);
            return Ok(english.to_string());
        }
        if let Some(id) = meeting
            && let Some((sums, n)) = self.votes.get(id)
            && *n >= LOCK_AFTER
        {
            return Ok(candidates[best(sums)].to_string());
        }
        let probs = detect(ctx, samples, &candidates)?;
        let Some(id) = meeting else {
            return Ok(candidates[best(&probs)].to_string());
        };
        let (sums, n) = self
            .votes
            .entry(id.to_string())
            .or_insert_with(|| (vec![0.0; candidates.len()], 0));
        if sums.len() != candidates.len() {
            *sums = vec![0.0; candidates.len()];
            *n = 0;
        }
        for (s, p) in sums.iter_mut().zip(&probs) {
            *s += p;
        }
        *n += 1;
        let pick = candidates[best(sums)].to_string();
        if *n == LOCK_AFTER {
            self.bus.send(AppEvent::Status(crate::tr!("This call is in {}", "השיחה ב{}", language_name(&pick))));
        }
        Ok(pick)
    }
}

/// Loads the model at `path` into `slot` unless it's already there.
fn ensure<'a>(
    slot: &'a mut Option<(PathBuf, WhisperContext)>,
    path: &Path,
    bus: &Bus,
) -> anyhow::Result<&'a WhisperContext> {
    if slot.as_ref().is_none_or(|(p, _)| p != path) {
        *slot = None;
        if !path.exists() {
            return Err(anyhow!(crate::lang::t(
                "The speech model isn't downloaded yet (Settings > Transcription)",
                "מודל התמלול עוד לא הורד (הגדרות > תמלול)",
            )));
        }
        bus.send(AppEvent::Status(crate::lang::t("Loading the speech model…", "טוען את מודל התמלול…").into()));
        let ctx = load(path)?;
        *slot = Some((path.to_path_buf(), ctx));
    }
    Ok(&slot.as_ref().expect("just loaded").1)
}

/// How likely the audio is in each candidate language, by Whisper's language detection.
fn detect(ctx: &WhisperContext, samples: &[f32], candidates: &[&str]) -> anyhow::Result<Vec<f32>> {
    let mut state = ctx.create_state().map_err(|e| anyhow!("whisper: {e}"))?;
    let audio = pad(samples);
    state
        .pcm_to_mel(&audio, threads() as usize)
        .map_err(|e| anyhow!("whisper: {e}"))?;
    let (_, probs) = state
        .lang_detect(0, threads() as usize)
        .map_err(|e| anyhow!("whisper: {e}"))?;
    Ok(candidates
        .iter()
        .map(|c| {
            whisper_rs::get_lang_id(c)
                .and_then(|id| probs.get(id as usize).copied())
                .unwrap_or(0.0)
        })
        .collect())
}

/// For one-off use: the language setting itself, or the likeliest of candidates such
/// as `he,en` for this audio.
pub fn pick_language(ctx: &WhisperContext, samples: &[f32], language: &str) -> anyhow::Result<String> {
    let candidates: Vec<&str> = language.split(',').map(str::trim).filter(|c| !c.is_empty()).collect();
    if candidates.len() < 2 {
        return Ok(language.to_string());
    }
    if !ctx.is_multilingual() {
        return Ok(candidates.iter().find(|c| **c == "en").unwrap_or(&candidates[0]).to_string());
    }
    let probs = detect(ctx, samples, &candidates)?;
    Ok(candidates[best(&probs)].to_string())
}

fn best(scores: &[f32]) -> usize {
    scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn language_name(code: &str) -> &str {
    match code {
        "he" => crate::lang::t("Hebrew", "עברית"),
        "en" => crate::lang::t("English", "אנגלית"),
        other => other,
    }
}

/// Whisper needs at least one second; pads short audio with silence.
fn pad(samples: &[f32]) -> std::borrow::Cow<'_, [f32]> {
    let min = RATE as usize + RATE as usize / 4;
    if samples.len() < min {
        let mut p = samples.to_vec();
        p.resize(min, 0.0);
        p.into()
    } else {
        samples.into()
    }
}

/// Tokens of the dictionary given to Whisper, which looks at no more than 224 of earlier text.
const HINT: usize = 200;

/// Runs Whisper on 16 kHz mono audio and corrects what the dictionary knows. Returns
/// (start ms, end ms, text) for each spoken segment. With `hinted`, the model is told the
/// dictionary's terms first. The Hebrew model isn't: in tests on real speech it learned
/// nothing from them and heard other words worse.
pub fn run(
    ctx: &WhisperContext,
    samples: &[f32],
    language: &str,
    single_segment: bool,
    dictionary: &[Entry],
    hinted: bool,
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
    if hinted
        && let Some(hint) = dictionary::hint(dictionary, HINT, |text| {
            ctx.tokenize(text, HINT + 1).map_or(HINT + 1, |t| t.len())
        })
    {
        params.set_initial_prompt(&hint);
    }
    let audio = pad(samples);
    state
        .full(params, &audio)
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
        out.push((t0, t1, dictionary::correct(&text, dictionary).0));
    }
    Ok(out)
}

/// Loads a model file for one-off use (the command line).
pub fn load(path: &std::path::Path) -> anyhow::Result<WhisperContext> {
    WhisperContext::new_with_params(path, WhisperContextParameters::default())
        .map_err(|e| anyhow!(crate::tr!("Can't load the speech model: {e} ({})", "לא ניתן לטעון את מודל התמלול: {e} ({})", path.display())))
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
    use super::{best, is_noise};

    #[test]
    fn best_picks_the_highest_score() {
        assert_eq!(best(&[0.2, 0.7]), 1);
        assert_eq!(best(&[0.9, 0.1]), 0);
    }

    #[test]
    fn noise_labels_are_not_speech() {
        assert!(is_noise("[BLANK_AUDIO]"));
        assert!(is_noise(" (music) "));
        assert!(is_noise("..."));
        assert!(!is_noise("Let's ship it (finally)."));
    }
}
