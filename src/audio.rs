//! Records the microphone and the computer's own sound into one mono MP3, each brought to the same level.
//! When both talk at the same time, the transcriber may lose what they say.
//!
//! Each source is converted to 48 kHz mono and queued by its callback. The recording thread takes
//! both against the clock, so a source that stops (nothing playing, unplugged headset) becomes
//! silence instead of shortening the file. The MP3 is appended as it is encoded: after a crash,
//! what was recorded can still be played. The same capture, without a file, feeds the level meters.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use mp3lame_encoder::{Bitrate, Builder, Encoder, FlushNoGap, Mode, MonoPcm, Quality};
use serde::Serialize;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
/// How far the recording runs behind the clock, so that late callbacks are not taken for silence.
const DELAY: f64 = 0.25;
/// Peak from which a source counts as heard (about -46 dBFS).
const HEARD: f32 = 0.005;
/// Level at which every voice is recorded (about -22 dBFS), and the most a quiet one is raised.
const TARGET: f32 = 0.08;
const MAX_GAIN: f32 = 12.0;
/// Below this (about -54 dBFS) there is only background: the gain does not follow it.
const VOICE: f32 = 0.002;
const FRAME: usize = 480;
/// Columns of the drawing of a finished recording.
const COLUMNS: usize = 85;

type Queue = Arc<Mutex<VecDeque<f32>>>;
type AnyError = Box<dyn std::error::Error + Send + Sync>;

/// What to capture. It can change while capturing, and is read again at once.
#[derive(Clone, Default)]
pub struct Input {
    /// Device id of the microphone. None, or a missing device, means the system default.
    pub mic: Option<String>,
    pub system: bool,
}

#[derive(Serialize, PartialEq, Clone)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

pub fn microphones() -> Vec<Mic> {
    let Ok(devices) = cpal::default_host().input_devices() else { return Vec::new() };
    devices
        .filter_map(|device| {
            let name = device.description().ok()?.name().to_owned();
            // The private device cpal creates to hear the system is not a microphone.
            (!name.starts_with("Cpal loopback")).then_some(Mic { id: device.id().ok()?.to_string(), name })
        })
        .collect()
}

/// What was really captured, to tell the user before the meeting is lost.
#[derive(Clone, Default, Debug)]
pub struct Heard {
    pub mic: bool,
    /// Also true when the system audio is off: that silence was asked for.
    pub system: bool,
    /// Recorded time, without the pauses.
    pub seconds: u64,
    /// The loudest [microphone, system] peaks along the recording.
    pub levels: Vec<[f32; 2]>,
}

/// What the capture thread and the app tell each other.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    paused: AtomicBool,
    input: Mutex<Input>,
    changed: AtomicBool,
    /// Loudest sample of each source since it was last read.
    peaks: [AtomicU32; 2],
    written: AtomicU64,
    quiet: [AtomicU64; 2],
}

/// A running capture: a recording, or only a measure of the levels.
pub struct Capture {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<Result<Heard, String>>>,
}

impl Capture {
    pub fn record(path: &Path, input: Input) -> Result<Self, String> {
        Self::start(Some(path.to_owned()), input)
    }

    pub fn monitor(input: Input) -> Result<Self, String> {
        Self::start(None, input)
    }

    /// Returns once at least one source is running, or with the reason why none is.
    fn start(path: Option<PathBuf>, input: Input) -> Result<Self, String> {
        let shared = Arc::new(Shared { input: Mutex::new(input), ..Shared::default() });
        let (ready_tx, ready_rx) = mpsc::channel();
        let (theirs, file) = (shared.clone(), path.clone());
        let thread = std::thread::spawn(move || {
            run(file.as_deref(), &theirs, ready_tx).map_err(|e| e.to_string())
        });
        match ready_rx.recv() {
            Ok(()) => Ok(Self { shared, thread: Some(thread) }),
            Err(_) => {
                if let Some(path) = path {
                    let _ = std::fs::remove_file(path);
                }
                Err(match thread.join() {
                    Ok(Err(e)) => e,
                    _ => "No se pudo abrir el audio".into(),
                })
            }
        }
    }

    /// Loudest sample of the microphone and of the computer since the last call.
    pub fn peaks(&self) -> [f32; 2] {
        [0, 1].map(|i| f32::from_bits(self.shared.peaks[i].swap(0, Ordering::Relaxed)))
    }

    /// Recorded time, without the pauses.
    pub fn seconds(&self) -> u64 {
        self.shared.written.load(Ordering::Relaxed) / RATE as u64
    }

    /// Recorded seconds since each source was last heard.
    pub fn quiet_seconds(&self) -> [u64; 2] {
        [0, 1].map(|i| self.shared.quiet[i].load(Ordering::Relaxed))
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn pause(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    pub fn set_input(&self, input: Input) {
        *self.shared.input.lock().unwrap() = input;
        self.shared.changed.store(true, Ordering::Relaxed);
    }

    pub fn stop(mut self) -> Result<Heard, String> {
        self.join()
    }

    fn join(&mut self) -> Result<Heard, String> {
        self.shared.stop.store(true, Ordering::Relaxed);
        match self.thread.take() {
            Some(thread) => thread.join().unwrap_or_else(|_| Err("La grabación terminó con un error".into())),
            None => Ok(Heard::default()),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

/// One capture source. It is reopened when the default device changes or its stream fails.
struct Source {
    system: bool,
    enabled: bool,
    /// Device id the user chose. The system default is used while it is missing.
    wanted: Option<String>,
    queue: Queue,
    failed: Arc<AtomicBool>,
    open: Option<(String, cpal::Stream)>,
    heard: bool,
    leveler: Leveler,
}

impl Source {
    fn new(system: bool) -> Self {
        Self { system, enabled: true, wanted: None, queue: Queue::default(), failed: Arc::default(), open: None, heard: false, leveler: Leveler::default() }
    }

    fn refresh(&mut self) -> Result<(), AnyError> {
        if !self.enabled {
            self.open = None;
            self.queue.lock().unwrap().clear();
            return Ok(());
        }
        let host = cpal::default_host();
        let device = self.wanted.as_deref()
            .and_then(|id| host.device_by_id(&id.parse().ok()?))
            .or_else(|| if self.system { host.default_output_device() } else { host.default_input_device() })
            .ok_or("no hay dispositivo de audio")?;
        let id = device.id()?.to_string();
        let same = self.open.as_ref().is_some_and(|(open, _)| *open == id);
        if same && !self.failed.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.open = None;
        self.failed = Arc::default();
        let stream = open_stream(&device, self.system, &self.queue, &self.failed)?;
        stream.play()?;
        self.open = Some((id, stream));
        Ok(())
    }

    /// The next samples of this source, leveled, and their peak before leveling. What is missing is silence.
    fn take(&mut self, count: usize) -> (Vec<f32>, f32) {
        let mut queue = self.queue.lock().unwrap();
        let mut peak = 0f32;
        let pcm = (0..count).map(|_| {
            let sample = queue.pop_front().unwrap_or(0.0);
            peak = peak.max(sample.abs());
            self.leveler.apply(sample)
        }).collect();
        self.heard |= peak > HEARD;
        // The device clock runs a little faster than ours: drop the backlog before it is noticeable.
        let backlog = (RATE as f64 * DELAY * 2.0) as usize;
        if queue.len() > backlog {
            let extra = queue.len() - backlog / 2;
            queue.drain(..extra);
        }
        (pcm, peak)
    }
}

/// Brings quiet and loud voices to the same level: the transcriber skips a voice much lower than the others.
struct Leveler {
    level: f32,
    gain: f32,
    energy: f32,
    count: usize,
}

impl Default for Leveler {
    fn default() -> Self {
        Self { level: TARGET, gain: 1.0, energy: 0.0, count: 0 }
    }
}

impl Leveler {
    fn apply(&mut self, sample: f32) -> f32 {
        self.energy += sample * sample;
        self.count += 1;
        if self.count == FRAME {
            let rms = (self.energy / FRAME as f32).sqrt();
            if rms > VOICE {
                // Down at once for a loud voice, up in about a second for a quiet one.
                self.level += (rms - self.level) * if rms > self.level { 0.1 } else { 0.01 };
            }
            (self.energy, self.count) = (0.0, 0);
        }
        let wanted = (TARGET / self.level).min(MAX_GAIN);
        self.gain += (wanted - self.gain) * 0.0004;
        sample * self.gain
    }
}

fn open_stream(device: &cpal::Device, system: bool, queue: &Queue, failed: &Arc<AtomicBool>) -> Result<cpal::Stream, AnyError> {
    // An input stream on an output device is a loopback capture (WASAPI, and CoreAudio from macOS 14.6).
    let config = if system { device.default_output_config()? } else { device.default_input_config()? };
    match config.sample_format() {
        SampleFormat::F32 => build::<f32>(device, config, queue, failed),
        SampleFormat::I16 => build::<i16>(device, config, queue, failed),
        SampleFormat::I32 => build::<i32>(device, config, queue, failed),
        SampleFormat::U16 => build::<u16>(device, config, queue, failed),
        SampleFormat::U8 => build::<u8>(device, config, queue, failed),
        other => Err(format!("formato de audio no compatible: {other}").into()),
    }
}

fn build<T: SizedSample + Send + 'static>(device: &cpal::Device, config: cpal::SupportedStreamConfig, queue: &Queue, failed: &Arc<AtomicBool>) -> Result<cpal::Stream, AnyError>
where
    f32: FromSample<T>,
{
    let channels = config.channels() as usize;
    let mut resampler = Resampler::new(config.sample_rate());
    let (queue, failed) = (queue.clone(), failed.clone());
    Ok(device.build_input_stream(
        config.into(),
        move |data: &[T], _: &_| {
            let mut queue = queue.lock().unwrap();
            for frame in data.chunks_exact(channels) {
                let sum: f32 = frame.iter().map(|s| f32::from_sample_(*s)).sum();
                resampler.push(sum / channels as f32, &mut queue);
            }
        },
        move |error: cpal::Error| {
            if !matches!(error.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
                failed.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?)
}

/// Linear interpolation to 48 kHz. Enough for speech: almost every device already runs at 44.1 or 48.
struct Resampler {
    step: f64,
    position: f64,
    previous: f32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self { step: rate as f64 / RATE as f64, position: 0.0, previous: 0.0 }
    }

    fn push(&mut self, sample: f32, out: &mut VecDeque<f32>) {
        while self.position < 1.0 {
            out.push_back(self.previous + (sample - self.previous) * self.position as f32);
            self.position += self.step;
        }
        self.position -= 1.0;
        self.previous = sample;
    }
}

struct Chunk {
    pcm: Vec<i16>,
    peaks: [f32; 2],
}

/// The two sources against the clock: how much is due, leaving the pauses out.
struct Tape {
    sources: [Source; 2],
    written: u64,
    /// Sample at which each source was last heard.
    heard_at: [u64; 2],
    paused_at: Option<Duration>,
    skipped: Duration,
}

impl Tape {
    fn new(input: &Input) -> Self {
        let mut tape = Self { sources: [Source::new(false), Source::new(true)], written: 0, heard_at: [0; 2], paused_at: None, skipped: Duration::ZERO };
        tape.set_input(input);
        tape
    }

    fn set_input(&mut self, input: &Input) {
        self.sources[0].wanted.clone_from(&input.mic);
        self.sources[1].enabled = input.system;
    }

    /// Opens what has to be open and returns why the rest could not be.
    fn refresh(&mut self) -> Vec<String> {
        self.sources.iter_mut().filter_map(|s| s.refresh().err().map(|e| e.to_string())).collect()
    }

    fn drain(&mut self) {
        self.sources.iter_mut().for_each(|s| s.queue.lock().unwrap().clear());
    }

    /// The samples due when `elapsed` has passed since the start, at most one second of them at a time.
    fn advance(&mut self, elapsed: Duration, paused: bool, stopping: bool) -> Option<Chunk> {
        match (paused, self.paused_at) {
            (true, None) => self.paused_at = Some(elapsed),
            (false, Some(at)) => {
                self.skipped += elapsed.saturating_sub(at);
                self.paused_at = None;
                self.drain();
            }
            _ => {}
        }
        // While paused, only what was captured before the pause is still due.
        let until = match self.paused_at {
            Some(at) => at,
            None if stopping => elapsed,
            None => elapsed.saturating_sub(Duration::from_secs_f64(DELAY)),
        };
        let target = (until.saturating_sub(self.skipped).as_secs_f64() * RATE as f64) as u64;
        if self.written >= target {
            if paused {
                self.drain();
            }
            return None;
        }
        let count = (target - self.written).min(RATE as u64) as usize;
        self.written += count as u64;
        let [(mine, mic), (others, system)] = self.sources.each_mut().map(|s| s.take(count));
        let peaks = [mic, system];
        for ((source, heard_at), peak) in self.sources.iter().zip(&mut self.heard_at).zip(peaks) {
            if !source.enabled || peak > HEARD {
                *heard_at = self.written;
            }
        }
        let pcm = mine.iter().zip(others).map(|(a, b)| ((a + b).clamp(-1.0, 1.0) * i16::MAX as f32) as i16).collect();
        Some(Chunk { pcm, peaks })
    }

    fn quiet_seconds(&self) -> [u64; 2] {
        self.heard_at.map(|at| (self.written - at) / RATE as u64)
    }
}

/// At most `most` columns, each with the loudest peak of its part of the recording.
fn reduce(history: &[[f32; 2]], most: usize) -> Vec<[f32; 2]> {
    let columns = history.len().min(most);
    (0..columns)
        .map(|i| {
            let part = &history[i * history.len() / columns..(i + 1) * history.len() / columns];
            part.iter().fold([0.0, 0.0], |a: [f32; 2], b| [a[0].max(b[0]).min(1.0), a[1].max(b[1]).min(1.0)])
        })
        .collect()
}

struct Mp3 {
    encoder: Encoder,
    file: File,
    encoded: Vec<u8>,
}

impl Mp3 {
    fn create(path: &Path) -> Result<Self, AnyError> {
        let encoder = Builder::new().ok_or("no se pudo crear el codificador")?
            .with_sample_rate(RATE)?
            .with_num_channels(1)?
            .with_mode(Mode::Mono)?
            .with_brate(Bitrate::Kbps64)?
            .with_quality(Quality::Good)?
            .with_to_write_vbr_tag(false)?
            .build()?;
        Ok(Self { encoder, file: File::create(path)?, encoded: Vec::new() })
    }

    fn write(&mut self, pcm: &[i16]) -> Result<(), AnyError> {
        self.encoded.clear();
        self.encoded.reserve(mp3lame_encoder::max_required_buffer_size(pcm.len()));
        self.encoder.encode_to_vec(MonoPcm(pcm), &mut self.encoded)?;
        self.file.write_all(&self.encoded)?;
        Ok(())
    }

    fn finish(mut self) -> Result<(), AnyError> {
        self.encoded.clear();
        self.encoded.reserve(7200);
        self.encoder.flush_to_vec::<FlushNoGap>(&mut self.encoded)?;
        self.file.write_all(&self.encoded)?;
        self.file.sync_all()?;
        Ok(())
    }
}

fn run(path: Option<&Path>, shared: &Shared, ready: mpsc::Sender<()>) -> Result<Heard, AnyError> {
    let mut tape = Tape::new(&shared.input.lock().unwrap());
    let errors = tape.refresh();
    if errors.len() == tape.sources.iter().filter(|s| s.enabled).count() {
        return Err(format!("No se pudo abrir el micrófono ni el sonido del equipo ({})", errors.join("; ")).into());
    }
    let mut mp3 = path.map(Mp3::create).transpose()?;
    let mut history = Vec::new();
    ready.send(())?;

    let start = Instant::now();
    let mut checked = Instant::now();
    loop {
        let stopping = shared.stop.load(Ordering::Relaxed);
        let paused = shared.paused.load(Ordering::Relaxed);
        let elapsed = start.elapsed();
        while let Some(chunk) = tape.advance(elapsed, paused, stopping) {
            for (shown, peak) in shared.peaks.iter().zip(chunk.peaks) {
                shown.store(f32::from_bits(shown.load(Ordering::Relaxed)).max(peak).to_bits(), Ordering::Relaxed);
            }
            if let Some(mp3) = &mut mp3 {
                history.push(chunk.peaks);
                mp3.write(&chunk.pcm)?;
            }
        }
        shared.written.store(tape.written, Ordering::Relaxed);
        for (shown, quiet) in shared.quiet.iter().zip(tape.quiet_seconds()) {
            shown.store(quiet, Ordering::Relaxed);
        }
        if stopping {
            break;
        }
        if shared.changed.swap(false, Ordering::Relaxed) || checked.elapsed() > Duration::from_secs(2) {
            tape.set_input(&shared.input.lock().unwrap());
            // A failure here (no device for now) is retried on the next round.
            tape.refresh();
            checked = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Some(mp3) = mp3 {
        mp3.finish()?;
    }
    let [mic, system] = &tape.sources;
    Ok(Heard { mic: mic.heard, system: system.heard || !system.enabled, seconds: tape.written / RATE as u64, levels: reduce(&history, COLUMNS) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_keeps_duration_and_level() {
        for rate in [16_000, 44_100, 48_000, 96_000] {
            let (mut resampler, mut out) = (Resampler::new(rate), VecDeque::new());
            (0..rate).for_each(|_| resampler.push(0.5, &mut out));
            assert!((out.len() as i64 - RATE as i64).abs() <= 2 * RATE as i64 / rate as i64 + 1, "{rate}: {}", out.len());
            assert!((out.back().unwrap() - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn both_sources_go_into_one_track_without_wrapping_around() {
        let mut tape = Tape::new(&Input { mic: None, system: true });
        push(&tape, 0.1, 2400);
        tape.sources[1].queue.lock().unwrap().extend(vec![0.2; 2400]);
        let chunk = tape.advance(Duration::from_millis(300), false, false).unwrap();
        assert!((chunk.pcm[0] as f32 / i16::MAX as f32 - 0.3).abs() < 0.001);
        assert_eq!(chunk.peaks, [0.1, 0.2]);
        push(&tape, 0.9, 2400);
        tape.sources[1].queue.lock().unwrap().extend(vec![0.9; 2400]);
        assert_eq!(tape.advance(Duration::from_millis(350), false, false).unwrap().pcm[0], i16::MAX);
    }

    #[test]
    fn the_file_has_one_channel() {
        let path = std::env::temp_dir().join(format!("anotio-mono-{}.mp3", std::process::id()));
        let mut mp3 = Mp3::create(&path).unwrap();
        mp3.write(&[1000; 48_000]).unwrap();
        mp3.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0);
        assert_eq!(bytes[3] >> 6, 3, "the channel mode of the first frame is mono");
    }

    #[test]
    fn a_silent_source_does_not_shorten_the_recording_and_a_backlog_is_dropped() {
        let mut source = Source::new(true);
        source.queue.lock().unwrap().extend([0.2; 10]);
        let (pcm, peak) = source.take(20);
        assert!(pcm.len() == 20 && pcm[9] > 0.0 && pcm[10] == 0.0 && peak == 0.2 && source.heard);
        source.queue.lock().unwrap().extend(vec![0.0; RATE as usize * 2]);
        source.take(20);
        assert!(source.queue.lock().unwrap().len() <= (RATE as f64 * DELAY * 2.0) as usize);
    }

    #[test]
    fn leveler_raises_a_quiet_voice_lowers_a_loud_one_and_leaves_the_background() {
        let settle = |amplitude: f32| {
            let mut leveler = Leveler::default();
            (0..RATE * 6).for_each(|i| { leveler.apply(amplitude * (i as f32 * 0.05).sin()); });
            leveler.gain
        };
        assert!((settle(0.02) * 0.02 * 0.707 - TARGET).abs() < 0.01);
        assert!((settle(0.6) * 0.6 * 0.707 - TARGET).abs() < 0.01);
        assert!((settle(0.001) - 1.0).abs() < 0.01);
    }

    fn push(tape: &Tape, sample: f32, samples: usize) {
        tape.sources[0].queue.lock().unwrap().extend(vec![sample; samples]);
    }

    fn run(tape: &mut Tape, millis: u64, paused: bool) -> Vec<f32> {
        std::iter::from_fn(|| tape.advance(Duration::from_millis(millis), paused, false)).map(|c| c.peaks[0]).collect()
    }

    #[test]
    fn a_pause_leaves_no_paused_audio_and_drains_the_queues() {
        let mut tape = Tape::new(&Input::default());
        push(&tape, 0.2, RATE as usize);
        run(&mut tape, 1250, false);
        assert_eq!(tape.written, RATE as u64);
        // What was captured before the pause is still written.
        push(&tape, 0.2, RATE as usize / 4);
        assert_eq!(run(&mut tape, 1250, true), [0.2]);
        assert_eq!(tape.written, RATE as u64 * 5 / 4);
        push(&tape, 0.9, 5000);
        assert!(run(&mut tape, 5000, true).is_empty());
        assert!(tape.sources[0].queue.lock().unwrap().is_empty());
        push(&tape, 0.9, 5000);
        assert!(run(&mut tape, 10_000, false).is_empty());
        assert!(tape.sources[0].queue.lock().unwrap().is_empty());
        push(&tape, 0.3, RATE as usize * 3 / 4);
        assert_eq!(run(&mut tape, 11_000, false), [0.3]);
        assert_eq!(tape.written, RATE as u64 * 2);
    }

    #[test]
    fn silence_is_counted_from_the_last_sound_without_the_pauses() {
        let mut tape = Tape::new(&Input { mic: None, system: true });
        push(&tape, 0.2, RATE as usize);
        run(&mut tape, 1250, false);
        assert_eq!(tape.quiet_seconds(), [0, 1]);
        run(&mut tape, 31_250, false);
        run(&mut tape, 31_250, true);
        run(&mut tape, 100_000, true);
        run(&mut tape, 110_000, false);
        run(&mut tape, 120_250, false);
        assert_eq!(tape.quiet_seconds(), [40, 41]);
        assert!(tape.sources[0].heard && !tape.sources[1].heard);
    }

    #[test]
    fn a_source_that_is_off_is_never_reported_as_silent() {
        let mut tape = Tape::new(&Input { mic: None, system: false });
        run(&mut tape, 60_250, false);
        assert_eq!(tape.quiet_seconds(), [60, 0]);
    }

    #[test]
    fn the_level_history_keeps_the_loudest_and_has_at_most_85_columns() {
        assert!(reduce(&[], 85).is_empty());
        assert_eq!(reduce(&[[0.1, 0.2], [0.3, 0.1]], 85), [[0.1, 0.2], [0.3, 0.1]]);
        let mut history = vec![[0.1, 0.1]; 1000];
        (history[503], history[999]) = ([0.9, 0.1], [0.1, 2.0]);
        let columns = reduce(&history, 85);
        assert_eq!(columns.len(), 85);
        assert_eq!(columns.iter().filter(|c| c[0] == 0.9).count(), 1);
        assert_eq!(columns[84], [0.1, 1.0]);
        assert_eq!(reduce(&history[..86], 85).len(), 85);
    }
}
