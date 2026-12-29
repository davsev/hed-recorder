//! Audio capture: microphone and computer audio, converted to 16 kHz mono for Whisper.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::settings::SystemAudio;

pub const RATE: u32 = 16_000;

/// An audio device the person can pick.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

pub fn input_devices() -> Vec<DeviceInfo> {
    list(true)
}

pub fn output_devices() -> Vec<DeviceInfo> {
    list(false)
}

fn list(input: bool) -> Vec<DeviceInfo> {
    let host = cpal::default_host();
    let devices = if input {
        host.input_devices().map(|d| d.collect::<Vec<_>>())
    } else {
        host.output_devices().map(|d| d.collect::<Vec<_>>())
    };
    devices
        .unwrap_or_default()
        .into_iter()
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let name = d
                .description()
                .map(|x| x.name().to_string())
                .unwrap_or_else(|_| id.clone());
            Some(DeviceInfo { id, name })
        })
        .collect()
}

/// Linear-interpolation resampler for one mono stream.
pub struct Resampler {
    step: f64,
    /// Position of the next output sample, in input samples, relative to the next input block.
    /// It lies in [-1, 0) between blocks; -1 is `prev`.
    pos: f64,
    prev: f32,
}

impl Resampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            step: from_rate as f64 / to_rate as f64,
            pos: 0.0,
            prev: 0.0,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        let last = input.len() as f64 - 1.0;
        while self.pos < last {
            let i0 = self.pos.floor();
            let frac = (self.pos - i0) as f32;
            let i0 = i0 as i64;
            let a = if i0 < 0 {
                self.prev
            } else {
                input[i0 as usize]
            };
            let b = input[(i0 + 1) as usize];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        self.prev = input[input.len() - 1];
    }
}

/// A running capture from one device. Samples arrive at 16 kHz mono in `buffer`.
pub struct Capture {
    _stream: cpal::Stream,
    pub buffer: Arc<Mutex<Vec<f32>>>,
    /// Recent loudness (RMS), as f32 bits.
    level: Arc<AtomicU32>,
    pub device_name: String,
}

impl Capture {
    pub fn level_handle(&self) -> Arc<AtomicU32> {
        self.level.clone()
    }

    /// How loud it is now, throwing the sound itself away.
    pub fn listen(&self) -> f32 {
        self.take();
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn take(&self) -> Vec<f32> {
        self.buffer
            .lock()
            .map(|mut b| std::mem::take(&mut *b))
            .unwrap_or_default()
    }
}

fn find_device(host: &cpal::Host, id: &str) -> Option<cpal::Device> {
    let id: cpal::DeviceId = id.parse().ok()?;
    host.device_by_id(&id)
}

/// Opens the microphone (`None`: the default one).
pub fn open_mic(id: Option<&str>) -> anyhow::Result<Capture> {
    let host = cpal::default_host();
    let device = match id {
        Some(id) => find_device(&host, id).or_else(|| host.default_input_device()),
        None => host.default_input_device(),
    }
    .ok_or_else(|| anyhow!(crate::lang::t("No microphone found", "לא נמצא מיקרופון")))?;
    open(device, true)
}

/// Opens the computer-audio source, or `None` when it is turned off.
pub fn open_system(choice: &SystemAudio) -> anyhow::Result<Option<Capture>> {
    let host = cpal::default_host();
    let device = match choice {
        SystemAudio::Off => return Ok(None),
        SystemAudio::DefaultOutput => host
            .default_output_device()
            .ok_or_else(|| anyhow!(crate::lang::t("No speaker or headphone output found", "לא נמצאו רמקולים או אוזניות")))?,
        SystemAudio::Device(id) => find_device(&host, id).ok_or_else(|| {
            anyhow!(crate::lang::t(
                "The computer-audio device is gone; pick another in Settings",
                "ההתקן של שמע המחשב לא נמצא. אפשר לבחור אחר בהגדרות",
            ))
        })?,
    };
    let as_input = device.supports_input();
    open(device, as_input).map(Some)
}

fn open(device: cpal::Device, as_input: bool) -> anyhow::Result<Capture> {
    let device_name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_default();
    let supported = if as_input {
        device.default_input_config()
    } else {
        // Recording an output device records what it plays (loopback).
        device.default_output_config()
    }
    .with_context(|| crate::tr!("Can't read the settings of {device_name}", "לא ניתן לקרוא את ההגדרות של {device_name}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let level = Arc::new(AtomicU32::new(0));
    let sink = Sink {
        channels: config.channels.max(1) as usize,
        resampler: Resampler::new(config.sample_rate, RATE),
        buffer: buffer.clone(),
        level: level.clone(),
        mono: Vec::new(),
        out: Vec::new(),
    };
    use cpal::SampleFormat as F;
    let stream = match format {
        F::F32 => build::<f32>(&device, config, sink),
        F::I16 => build::<i16>(&device, config, sink),
        F::U16 => build::<u16>(&device, config, sink),
        F::I32 => build::<i32>(&device, config, sink),
        F::I8 => build::<i8>(&device, config, sink),
        F::U8 => build::<u8>(&device, config, sink),
        F::F64 => build::<f64>(&device, config, sink),
        other => {
            return Err(anyhow!(
                "{device_name} uses an unsupported sample format ({other})"
            ));
        }
    }
    .with_context(|| crate::tr!("Can't record from {device_name}", "לא ניתן להקליט מ-{device_name}"))?;
    stream
        .play()
        .with_context(|| crate::tr!("Can't start recording from {device_name}", "לא ניתן להתחיל להקליט מ-{device_name}"))?;
    Ok(Capture {
        _stream: stream,
        buffer,
        level,
        device_name,
    })
}

struct Sink {
    channels: usize,
    resampler: Resampler,
    buffer: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    mono: Vec<f32>,
    out: Vec<f32>,
}

impl Sink {
    fn push(&mut self) {
        self.out.clear();
        self.resampler.process(&self.mono, &mut self.out);
        if !self.out.is_empty() {
            let rms = rms(&self.out);
            let old = f32::from_bits(self.level.load(Ordering::Relaxed));
            self.level
                .store((old * 0.7 + rms * 0.3).to_bits(), Ordering::Relaxed);
        }
        if let Ok(mut b) = self.buffer.lock() {
            b.extend_from_slice(&self.out);
        }
    }
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut sink: Sink,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| {
            let ch = sink.channels;
            sink.mono.clear();
            sink.mono.extend(data.chunks(ch).map(|frame| {
                frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / frame.len() as f32
            }));
            sink.push();
        },
        |err| log::warn!("audio stream: {err}"),
        None,
    )
}

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// A piece of audio ready to transcribe.
#[derive(Debug)]
pub struct Chunk {
    /// Where it starts, in samples since the recording began.
    pub start: u64,
    pub samples: Vec<f32>,
}

/// Cuts a stream into pieces for Whisper: at a pause once a piece is long enough, or at the
/// quietest moment near the limit when nobody pauses. Silent pieces are dropped.
pub struct Chunker {
    buf: Vec<f32>,
    start: u64,
    min: usize,
    max: usize,
}

const WINDOW: usize = (RATE / 10) as usize; // 100 ms
/// Anything quieter is silence.
pub const SILENCE: f32 = 0.002;

impl Chunker {
    pub fn new(min_secs: f32, max_secs: f32) -> Self {
        Self {
            buf: Vec::new(),
            start: 0,
            min: (min_secs * RATE as f32) as usize,
            max: (max_secs * RATE as f32) as usize,
        }
    }

    pub fn push(&mut self, samples: &[f32]) -> Vec<Chunk> {
        self.buf.extend_from_slice(samples);
        let mut out = Vec::new();
        while self.buf.len() >= self.max {
            let cut = self.quietest_cut();
            self.emit(cut, &mut out);
        }
        if self.buf.len() >= self.min {
            let tail = &self.buf[self.buf.len() - 5 * WINDOW..];
            let whole = rms(&self.buf);
            if rms(tail) < whole * 0.35 || rms(tail) < SILENCE {
                let n = self.buf.len();
                self.emit(n, &mut out);
            }
        }
        out
    }

    /// Whatever is left, when the recording stops.
    pub fn flush(&mut self) -> Option<Chunk> {
        let mut out = Vec::new();
        let n = self.buf.len();
        self.emit(n, &mut out);
        out.pop()
    }

    /// The end of the quietest 100 ms in the last third of a full piece.
    fn quietest_cut(&self) -> usize {
        let from = self.max * 2 / 3;
        let mut best = self.max;
        let mut best_rms = f32::MAX;
        let mut i = from;
        while i + WINDOW <= self.max {
            let r = rms(&self.buf[i..i + WINDOW]);
            if r < best_rms {
                best_rms = r;
                best = i + WINDOW / 2;
            }
            i += WINDOW / 2;
        }
        best
    }

    fn emit(&mut self, n: usize, out: &mut Vec<Chunk>) {
        if n == 0 {
            return;
        }
        let samples: Vec<f32> = self.buf.drain(..n).collect();
        let start = self.start;
        self.start += n as u64;
        // Whisper wants at least a second of audio.
        if samples.len() >= RATE as usize && rms(&samples) >= SILENCE {
            out.push(Chunk { start, samples });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(secs: f32, amp: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize)
            .map(|i| amp * (i as f32 * 0.07).sin())
            .collect()
    }

    #[test]
    fn resampling_48k_gives_a_third_as_many_samples_across_blocks() {
        let mut r = Resampler::new(48_000, 16_000);
        let mut out = Vec::new();
        for _ in 0..100 {
            r.process(&vec![0.5; 480], &mut out);
        }
        let expected = 48_000 / 3;
        assert!(
            (out.len() as i64 - expected as i64).abs() <= 2,
            "{}",
            out.len()
        );
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn resampling_odd_rates_does_not_drift() {
        let mut r = Resampler::new(44_100, 16_000);
        let mut out = Vec::new();
        for _ in 0..441 {
            r.process(&[0.1; 100], &mut out);
        }
        assert!((out.len() as i64 - 16_000).abs() <= 2, "{}", out.len());
    }

    #[test]
    fn chunker_cuts_at_a_pause_and_drops_silence() {
        let mut c = Chunker::new(5.0, 25.0);
        let mut chunks = c.push(&tone(7.0, 0.3));
        assert!(chunks.is_empty(), "no pause yet");
        chunks.extend(c.push(&vec![0.0; RATE as usize]));
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].start, 0);
        // A long silence produces nothing.
        assert!(c.push(&vec![0.0; 10 * RATE as usize]).is_empty());
        assert!(c.flush().is_none());
    }

    #[test]
    fn chunker_splits_long_speech_and_keeps_time_positions() {
        let mut c = Chunker::new(5.0, 20.0);
        let chunks = c.push(&tone(50.0, 0.3));
        assert!(chunks.len() >= 2);
        for pair in chunks.windows(2) {
            assert_eq!(pair[0].start + pair[0].samples.len() as u64, pair[1].start);
        }
        assert!(
            chunks
                .iter()
                .all(|ch| ch.samples.len() <= 20 * RATE as usize)
        );
    }
}
