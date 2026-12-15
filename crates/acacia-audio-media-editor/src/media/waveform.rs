//! A clip's waveform: the lowest and highest sample of every few frames, per
//! channel, worked out on a thread of its own and kept by the content it came
//! from, so that reimporting different bytes misses and reimporting the same
//! bytes does not.

use std::collections::VecDeque;
use std::fmt;
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::iter::repeat_n;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use acacia_audio::AudioError;
use acacia_audio_codec::stream::decoder::{AudioDecoder, open_bytes};

use acacia_audio_session_editor::output::{PreviewOutputError, codec_of};

/// Failure when computing, loading, or scheduling waveform peaks.
#[derive(Debug)]
pub enum WaveformError {
    NoChannels,
    Decode(AudioError),
    ReadFile { path: PathBuf, source: io::Error },
    Codec(PreviewOutputError),
    OpenDecoder { path: PathBuf, source: AudioError },
    SpawnWorker(io::Error),
    WorkerStopped,
}

impl From<PreviewOutputError> for WaveformError {
    fn from(error: PreviewOutputError) -> Self {
        Self::Codec(error)
    }
}

impl fmt::Display for WaveformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoChannels => write!(f, "The clip has no channels."),
            Self::Decode(error) => write!(f, "{error}"),
            Self::ReadFile { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Codec(error) => write!(f, "{error}"),
            Self::OpenDecoder { path, source } => write!(f, "{}: {source}", path.display()),
            Self::SpawnWorker(error) => write!(f, "Could not start on the waveform: {error}"),
            Self::WorkerStopped => write!(f, "The waveform stopped unexpectedly."),
        }
    }
}

impl std::error::Error for WaveformError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) | Self::OpenDecoder { source: error, .. } => Some(error),
            Self::ReadFile { source, .. } | Self::SpawnWorker(source) => Some(source),
            Self::Codec(error) => Some(error),
            Self::NoChannels | Self::WorkerStopped => None,
        }
    }
}

/// How many frames to decode between looks at whether anyone still wants them.
const CHUNK_FRAMES: usize = 4096;
/// The frames of a bucket to start with. A long clip doubles it as it goes.
const FIRST_BUCKET_FRAMES: u64 = 64;
/// The most buckets a channel keeps, which bounds a clip of any length.
const MAX_BUCKETS: usize = 1 << 16;
/// How many clips' peaks to keep.
const CACHED_CLIPS: usize = 16;
/// The narrowest the view goes.
const MIN_SHOWN_FRAMES: u64 = FIRST_BUCKET_FRAMES * 8;

/// The lowest and highest sample of each bucket of frames, per channel.
#[derive(Debug, PartialEq)]
pub struct Peaks {
    sample_rate: u32,
    channels: usize,
    frames: u64,
    bucket_frames: u64,
    /// `[low, high]` of every channel of the first bucket, then of the next.
    buckets: Vec<[f32; 2]>,
}

impl Peaks {
    fn new(sample_rate: u32, channels: usize) -> Self {
        Self {
            sample_rate,
            channels,
            frames: 0,
            bucket_frames: FIRST_BUCKET_FRAMES,
            buckets: Vec::new(),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    fn bucket_count(&self) -> usize {
        self.buckets.len() / self.channels
    }

    /// Take in whole frames, interleaved.
    fn add(&mut self, samples: &[f32]) {
        for frame in samples.chunks_exact(self.channels) {
            if self.frames.is_multiple_of(self.bucket_frames) {
                if self.bucket_count() == MAX_BUCKETS {
                    self.merge();
                }
                self.buckets
                    .extend(repeat_n([f32::INFINITY, f32::NEG_INFINITY], self.channels));
            }
            let current = self.buckets.len() - self.channels;
            for (bucket, sample) in self.buckets[current..].iter_mut().zip(frame) {
                bucket[0] = bucket[0].min(*sample);
                bucket[1] = bucket[1].max(*sample);
            }
            self.frames += 1;
        }
    }

    /// Double the frames of a bucket, which halves how many there are.
    fn merge(&mut self) {
        let channels = self.channels;
        let merged = self.bucket_count() / 2;
        for bucket in 0..merged {
            for channel in 0..channels {
                let first = self.buckets[bucket * 2 * channels + channel];
                let second = self.buckets[(bucket * 2 + 1) * channels + channel];
                self.buckets[bucket * channels + channel] = [first[0].min(second[0]), first[1].max(second[1])];
            }
        }
        self.buckets.truncate(merged * channels);
        self.bucket_frames *= 2;
    }

    /// `[low, high]` of `channel` across each of `columns` even parts of
    /// `frames`. A column past the end of the clip reads as silence.
    pub fn view(&self, channel: usize, frames: Range<u64>, columns: usize) -> Vec<[f32; 2]> {
        let span = frames.end.saturating_sub(frames.start);
        let last_bucket = self.bucket_count() as u64;
        (0..columns as u64)
            .map(|column| {
                let start = frames.start + span * column / columns as u64;
                let end = (frames.start + span * (column + 1) / columns as u64).max(start + 1);
                let buckets = start / self.bucket_frames..(end - 1) / self.bucket_frames + 1;
                let mut seen = [f32::INFINITY, f32::NEG_INFINITY];
                for bucket in buckets.start.min(last_bucket)..buckets.end.min(last_bucket) {
                    let peak = self.buckets[bucket as usize * self.channels + channel];
                    seen = [seen[0].min(peak[0]), seen[1].max(peak[1])];
                }
                if seen[0] > seen[1] { [0.0, 0.0] } else { seen }
            })
            .collect()
    }
}

/// Work out the peaks of everything `decoder` holds, or nothing once `cancel`
/// is set.
pub fn compute(decoder: &mut dyn AudioDecoder, cancel: &AtomicBool) -> Result<Option<Peaks>, WaveformError> {
    let channels = usize::from(decoder.channels());
    if channels == 0 {
        return Err(WaveformError::NoChannels);
    }
    let mut peaks = Peaks::new(decoder.sample_rate(), channels);
    let mut chunk = vec![0.0; CHUNK_FRAMES * channels];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let frames = decoder
            .decode(&mut chunk, CHUNK_FRAMES)
            .map_err(WaveformError::Decode)?;
        if frames == 0 {
            return Ok(Some(peaks));
        }
        peaks.add(&chunk[..frames * channels]);
    }
}

/// What a file's bytes are, whatever it is called and however it was imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ContentId {
    length: usize,
    digest: u64,
}

impl ContentId {
    fn of(bytes: &[u8]) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(bytes);
        Self {
            length: bytes.len(),
            digest: hasher.finish(),
        }
    }
}

/// The peaks of the clips seen last, the oldest first.
#[derive(Default)]
struct PeaksCache {
    clips: VecDeque<(ContentId, Arc<Peaks>)>,
}

impl PeaksCache {
    fn get(&self, id: ContentId) -> Option<Arc<Peaks>> {
        self.clips
            .iter()
            .find(|(cached, _)| *cached == id)
            .map(|(_, peaks)| peaks.clone())
    }

    fn insert(&mut self, id: ContentId, peaks: Arc<Peaks>) {
        self.clips.retain(|(cached, _)| *cached != id);
        if self.clips.len() == CACHED_CLIPS {
            self.clips.pop_front();
        }
        self.clips.push_back((id, peaks));
    }
}

type Generated = Result<(ContentId, Arc<Peaks>), WaveformError>;

struct Job {
    cancel: Arc<AtomicBool>,
    finished: Receiver<Generated>,
    #[cfg(test)]
    stopped: Option<Receiver<()>>,
}

/// One waveform being worked out at a time, and the ones already known. Peaks
/// reach the cache only through `poll`, so a cancelled job leaves nothing.
#[derive(Default)]
pub struct Waveforms {
    cache: Arc<Mutex<PeaksCache>>,
    job: Option<Job>,
}

impl Waveforms {
    /// Start on the waveform of `file`, abandoning whatever came before.
    pub fn request(&mut self, file: &Path) -> Result<(), WaveformError> {
        self.cancel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, finished) = mpsc::channel();
        #[cfg(test)]
        let (done, stopped) = mpsc::channel();
        let (cache, file, stop): (_, PathBuf, _) = (self.cache.clone(), file.to_owned(), cancel.clone());
        thread::Builder::new()
            .name("acacia-audio-waveform".to_owned())
            .spawn(move || {
                #[cfg(test)]
                let _done = JobFinished(done);
                if let Some(generated) = generate(&file, &cache, &stop).transpose() {
                    let _ = send.send(generated);
                }
            })
            .map_err(WaveformError::SpawnWorker)?;
        self.job = Some(Job {
            cancel,
            finished,
            #[cfg(test)]
            stopped: Some(stopped),
        });
        Ok(())
    }

    /// The requested waveform, once it is there.
    pub fn poll(&mut self) -> Option<Result<Arc<Peaks>, WaveformError>> {
        let received = self.job.as_ref()?.finished.try_recv();
        let answer = match received {
            Ok(Ok((id, peaks))) => {
                self.cache
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(id, peaks.clone());
                Ok(peaks)
            }
            Ok(Err(error)) => Err(error),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(WaveformError::WorkerStopped),
        };
        self.job = None;
        Some(answer)
    }

    /// Abandon the waveform being worked out. Nothing of it will ever show up.
    pub fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Release);
        }
    }
}

impl Drop for Waveforms {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn generate(
    file: &Path,
    cache: &Mutex<PeaksCache>,
    cancel: &AtomicBool,
) -> Result<Option<(ContentId, Arc<Peaks>)>, WaveformError> {
    let bytes = std::fs::read(file).map_err(|source| WaveformError::ReadFile {
        path: file.to_owned(),
        source,
    })?;
    let id = ContentId::of(&bytes);
    let known = cache.lock().unwrap_or_else(PoisonError::into_inner).get(id);
    if let Some(peaks) = known {
        return Ok(Some((id, peaks)));
    }
    let codec = codec_of(file)?;
    let mut decoder = open_bytes(codec, &bytes).map_err(|source| WaveformError::OpenDecoder {
        path: file.to_owned(),
        source,
    })?;
    Ok(compute(decoder.as_mut(), cancel)?.map(|peaks| (id, Arc::new(peaks))))
}

/// Which part of a clip shows, and which of its channels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveformView {
    total: u64,
    channels: usize,
    shown: Range<u64>,
    /// One channel alone, or all of them in lanes.
    channel: Option<usize>,
}

impl WaveformView {
    /// All of a clip, every channel.
    pub fn of(peaks: &Peaks) -> Self {
        Self {
            total: peaks.frames(),
            channels: peaks.channels(),
            shown: 0..peaks.frames(),
            channel: None,
        }
    }

    /// Go on with new peaks. A clip of another shape shows whole.
    pub fn follow(&mut self, peaks: &Peaks) {
        if self.total != peaks.frames() || self.channels != peaks.channels() {
            *self = Self::of(peaks);
        }
    }

    pub fn shown(&self) -> Range<u64> {
        self.shown.clone()
    }

    pub fn fit(&mut self) {
        self.shown = 0..self.total;
    }

    pub fn zoom_in(&mut self) {
        let span = self.shown.end - self.shown.start;
        self.show_around((span / 2).max(MIN_SHOWN_FRAMES.min(self.total)));
    }

    pub fn zoom_out(&mut self) {
        let span = self.shown.end - self.shown.start;
        self.show_around(span.saturating_mul(2).min(self.total));
    }

    /// Keep the middle of the view where it is, as far as the clip allows.
    fn show_around(&mut self, span: u64) {
        let middle = (self.shown.start + self.shown.end) / 2;
        let start = middle.saturating_sub(span / 2).min(self.total - span);
        self.shown = start..start + span;
    }

    /// Move half a view towards the end or the start of the clip.
    pub fn scroll(&mut self, forward: bool) {
        let span = self.shown.end - self.shown.start;
        let start = if forward {
            (self.shown.start + span / 2).min(self.total - span)
        } else {
            self.shown.start.saturating_sub(span / 2)
        };
        self.shown = start..start + span;
    }

    /// All the channels, then each alone, then all of them again.
    pub fn next_channel(&mut self) {
        self.channel = match self.channel {
            None if self.channels > 1 => Some(0),
            Some(channel) if channel + 1 < self.channels => Some(channel + 1),
            _ => None,
        };
    }

    pub fn channels_shown(&self) -> Range<usize> {
        match self.channel {
            Some(channel) => channel..channel + 1,
            None => 0..self.channels,
        }
    }

    /// How the channel button reads.
    pub fn channel_label(&self) -> String {
        match self.channel {
            Some(channel) => format!("Channel {}", channel + 1),
            None => "All Channels".to_owned(),
        }
    }

    /// Where `frame` falls across `width`, which may be outside it.
    fn x(&self, frame: u64, width: f32) -> f32 {
        let span = (self.shown.end - self.shown.start).max(1);
        (frame as f64 - self.shown.start as f64) as f32 / span as f32 * width
    }

    /// One upright stroke per column, each shown channel in a lane of its own.
    pub fn wave_path(&self, peaks: &Peaks, width: f32, height: f32) -> String {
        let shown = self.channels_shown();
        let lane = height / shown.len().max(1) as f32;
        let mut path = String::new();
        for (index, channel) in shown.enumerate() {
            let middle = lane * (index as f32 + 0.5);
            let columns = peaks.view(channel, self.shown(), width as usize);
            for (x, [low, high]) in columns.into_iter().enumerate() {
                // Silence still draws, as the line it is.
                let top = middle - (high * lane / 2.0).max(0.5);
                let bottom = middle - (low * lane / 2.0).min(-0.5);
                path.push_str(&format!("M {x} {top:.1} L {x} {bottom:.1} "));
            }
        }
        path
    }

    /// The outline of `frames`, cut off at the edges of the view.
    pub fn selection_path(&self, frames: &Range<u64>, width: f32, height: f32) -> String {
        let left = self.x(frames.start, width);
        let right = self.x(frames.end, width);
        if right < 0.0 || left > width {
            return String::new();
        }
        let (left, right) = (left.max(0.0), right.min(width));
        format!("M {left:.1} 0 L {right:.1} 0 L {right:.1} {height} L {left:.1} {height} Z")
    }

    /// A line at `frame`, or nothing when it is out of view.
    pub fn playhead_path(&self, frame: u64, width: f32, height: f32) -> String {
        let x = self.x(frame, width);
        if (0.0..=width).contains(&x) {
            format!("M {x:.1} 0 L {x:.1} {height}")
        } else {
            String::new()
        }
    }
}

#[cfg(test)]
struct JobFinished(mpsc::Sender<()>);

#[cfg(test)]
impl Drop for JobFinished {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[cfg(test)]
#[path = "../tests/media/waveform.rs"]
mod tests;
