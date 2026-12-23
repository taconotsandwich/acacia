//! The half of the loaded driver that its callback thread uses.
//!
//! ASIO callbacks carry no user pointer, so one [`Realtime`] serves whichever
//! driver is loaded. Everything a driver can call here returns without
//! allocating or waiting: the callback thread only tries locks, and whoever
//! holds one it wants is replacing exactly what it guards.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use cpal::{
    Data, Error, FrameCount, InputCallbackInfo, InputStreamTimestamp, OutputCallbackInfo, OutputStreamTimestamp,
    SampleRate, StreamInstant,
};

use super::sample::NativeSample;

/// Streams one driver can carry at a time.
pub(super) const MAX_STREAMS: usize = 16;

/// The `asioMessage` selectors the host answers.
pub(super) mod selector {
    pub(in super::super) const SELECTOR_SUPPORTED: i32 = 1;
    pub(in super::super) const ENGINE_VERSION: i32 = 2;
    pub(in super::super) const RESET_REQUEST: i32 = 3;
    pub(in super::super) const BUFFER_SIZE_CHANGE: i32 = 4;
    pub(in super::super) const RESYNC_REQUEST: i32 = 5;
    pub(in super::super) const LATENCIES_CHANGED: i32 = 6;
    pub(in super::super) const SUPPORTS_TIME_INFO: i32 = 7;
    pub(in super::super) const OVERLOAD: i32 = 15;
}

/// The ASIO version the host implements.
const HOST_VERSION: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Input,
    Output,
}

bitflags::bitflags! {
    /// What the notice thread has to act on.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Notices: u8 {
        const RESET = 1;
        const RESYNC = 1 << 1;
        const BUFFER_SIZE = 1 << 2;
        const SAMPLE_RATE = 1 << 3;
        /// The driver refused to run again after a failed change.
        const LOST = 1 << 4;
        const PANICKED = 1 << 5;
        const LATENCIES = 1 << 6;
        const OVERLOAD = 1 << 7;
    }
}

impl Notices {
    /// Why the streams have to be rebuilt, if they do.
    pub(super) fn invalidation(self) -> Option<&'static str> {
        [
            (Self::LOST, "The ASIO driver could not restart its running streams"),
            (Self::PANICKED, "A stream callback panicked on the ASIO driver's thread"),
            (Self::SAMPLE_RATE, "The ASIO driver changed its sample rate"),
            (Self::BUFFER_SIZE, "The ASIO driver changed its buffer size"),
            (Self::RESET, "Stream reset was requested by the ASIO driver"),
            (
                Self::RESYNC,
                "Stream resynchronization was requested by the ASIO driver",
            ),
        ]
        .into_iter()
        .find_map(|(notice, message)| self.contains(notice).then_some(message))
    }
}

/// Nothing runs, or the driver is starting: some USB drivers ask for resets
/// while they start, and those mean nothing.
const DEAF: u8 = 0;
const RUNNING: u8 = 1;
/// The streams have to be rebuilt and no callback runs.
const INVALID: u8 = 2;

pub(super) type ErrorCallback = Box<dyn FnMut(Error) + Send>;

/// The part of a stream its handle, the callback thread and the notice thread share.
pub(super) struct StreamState {
    pub(super) playing: AtomicBool,
    pub(super) closed: AtomicBool,
    on_error: Mutex<ErrorCallback>,
}

impl StreamState {
    pub(super) fn new(on_error: ErrorCallback) -> Self {
        Self {
            playing: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            on_error: Mutex::new(on_error),
        }
    }

    /// Hands an error to the stream's owner, unless the stream is gone.
    pub(super) fn report(&self, error: Error) {
        if !self.closed.load(Ordering::Acquire) {
            wait(&self.on_error)(error);
        }
    }
}

type InputCallback = dyn FnMut(&Data, &InputCallbackInfo) + Send;
type OutputCallback = dyn FnMut(&mut Data, &OutputCallbackInfo) + Send;

pub(super) enum DataCallback {
    Input(Box<InputCallback>),
    Output(Box<OutputCallback>),
}

impl DataCallback {
    pub(super) const fn direction(&self) -> Direction {
        match self {
            Self::Input(_) => Direction::Input,
            Self::Output(_) => Direction::Output,
        }
    }
}

/// A stream as the callback thread runs it.
pub(super) struct StreamWork {
    callback: DataCallback,
    state: Arc<StreamState>,
    sample: NativeSample,
    channels: usize,
    /// Interleaved samples of one buffer, in words to align every format.
    storage: Box<[u64]>,
    /// Samples in `storage`.
    len: usize,
    /// The last capture or playback time given out, which never goes back.
    floor: u64,
}

impl StreamWork {
    pub(super) fn new(
        callback: DataCallback,
        state: Arc<StreamState>,
        sample: NativeSample,
        channels: u16,
        frames: FrameCount,
    ) -> Self {
        let channels = usize::from(channels);
        let len = channels * frames as usize;
        let bytes = len * sample.format().sample_size();
        Self {
            callback,
            state,
            sample,
            channels,
            storage: vec![0; bytes.div_ceil(size_of::<u64>())].into(),
            len,
            floor: 0,
        }
    }

    /// Runs the stream for one half of the driver's buffers.
    fn run(&mut self, buffers: &mut NativeBuffers, half: usize, now: u64, latency: u64) {
        let format = self.sample.format();
        let (sample, channels) = (self.sample, self.channels);
        let bytes = self.len * format.sample_size();
        let storage = self.storage.as_mut_ptr();
        // SAFETY: `new` made `storage` hold at least `bytes` bytes, any byte is
        // a valid `u8` and a valid part of a `u64`, and `self` is borrowed mutably.
        let samples = unsafe { std::slice::from_raw_parts_mut(storage.cast::<u8>(), bytes) };
        let instant = StreamInstant::from_nanos;
        match &mut self.callback {
            DataCallback::Input(callback) => {
                for (channel, native) in buffers.half(Direction::Input, half).take(channels).enumerate() {
                    sample.read_channel(native, samples, channel, channels);
                }
                self.floor = self.floor.max(now.saturating_sub(latency));
                let info = InputCallbackInfo::new(InputStreamTimestamp {
                    callback: instant(now),
                    capture: instant(self.floor),
                });
                // SAFETY: `storage` holds `len` samples of `format`, whose
                // alignment is at most that of a `u64`, and outlives `data`.
                let data = unsafe { Data::from_parts(storage.cast(), self.len, format) };
                callback(&data, &info);
            }
            DataCallback::Output(callback) => {
                samples.fill(0);
                self.floor = self.floor.max(now.saturating_add(latency));
                let info = OutputCallbackInfo::new(OutputStreamTimestamp {
                    callback: instant(now),
                    playback: instant(self.floor),
                });
                // SAFETY: as for input, and nothing else touches `storage`
                // while the callback writes through `data`.
                let mut data = unsafe { Data::from_parts(storage.cast(), self.len, format) };
                callback(&mut data, &info);
                // SAFETY: as for the first slice, which is not used again.
                let samples = unsafe { std::slice::from_raw_parts(storage.cast::<u8>().cast_const(), bytes) };
                for (channel, native) in buffers.half(Direction::Output, half).take(channels).enumerate() {
                    sample.mix_channel(samples, native, channel, channels);
                }
            }
        }
    }
}

/// The two halves of every channel buffer a driver made, inputs first.
pub(super) struct ChannelPointers(pub(super) Vec<[*mut u8; 2]>);

// SAFETY: the pointers name memory of the driver, which any thread of the
// process may use; ASIO itself has the host fill it from the driver's thread.
unsafe impl Send for ChannelPointers {}

/// A driver's channel buffers while it may run.
pub(super) struct NativeBuffers {
    inputs: Vec<[NonNull<u8>; 2]>,
    outputs: Vec<[NonNull<u8>; 2]>,
    /// Bytes in one half of an input and of an output channel.
    input_bytes: usize,
    output_bytes: usize,
    /// The half served last. Some drivers call twice for the same half.
    served: Option<usize>,
}

// SAFETY: as for `ChannelPointers`.
unsafe impl Send for NativeBuffers {}

impl NativeBuffers {
    /// The buffers behind `pointers`, or `None` when one is null or some are missing.
    ///
    /// # Safety
    ///
    /// The first `input.0` pointers name input channels and the rest output
    /// channels. Each points to `frames` samples of its direction's layout that
    /// nothing else uses during a callback, for as long as the value lives.
    pub(super) unsafe fn new(
        pointers: &ChannelPointers,
        input: (u16, Option<NativeSample>),
        output: (u16, Option<NativeSample>),
        frames: FrameCount,
    ) -> Option<Self> {
        let channels = pointers
            .0
            .iter()
            .map(|[first, second]| Some([NonNull::new(*first)?, NonNull::new(*second)?]))
            .collect::<Option<Vec<_>>>()?;
        if channels.len() != usize::from(input.0) + usize::from(output.0) {
            return None;
        }
        let bytes = |sample: Option<NativeSample>| sample.map_or(0, |sample| sample.bytes() * frames as usize);
        let (inputs, outputs) = channels.split_at(usize::from(input.0));
        Some(Self {
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
            input_bytes: bytes(input.1),
            output_bytes: bytes(output.1),
            served: None,
        })
    }

    /// One half of each channel buffer of a direction.
    fn half(&mut self, direction: Direction, half: usize) -> impl Iterator<Item = &mut [u8]> {
        let (channels, bytes) = match direction {
            Direction::Input => (&self.inputs, self.input_bytes),
            Direction::Output => (&self.outputs, self.output_bytes),
        };
        channels.iter().filter_map(move |halves| {
            let start = halves.get(half)?;
            // SAFETY: `new` was promised that each pointer names `bytes` bytes
            // for the life of `self`, and `self` is borrowed mutably while the
            // iterator hands out each channel once.
            Some(unsafe { std::slice::from_raw_parts_mut(start.as_ptr(), bytes) })
        })
    }
}

pub(super) struct Realtime {
    buffers: Mutex<Option<NativeBuffers>>,
    streams: [Mutex<Option<StreamWork>>; MAX_STREAMS],
    state: AtomicU8,
    notices: AtomicU8,
    /// The thread that acts on `notices`.
    listener: OnceLock<Thread>,
    sample_rate: AtomicU32,
    /// Nanoseconds between the hardware and a callback.
    input_latency: AtomicU64,
    output_latency: AtomicU64,
    /// What stream times count from.
    epoch: Instant,
}

impl Realtime {
    pub(super) fn new() -> Self {
        Self {
            buffers: Mutex::new(None),
            streams: [const { Mutex::new(None) }; MAX_STREAMS],
            state: AtomicU8::new(DEAF),
            notices: AtomicU8::new(0),
            listener: OnceLock::new(),
            sample_rate: AtomicU32::new(0),
            input_latency: AtomicU64::new(0),
            output_latency: AtomicU64::new(0),
            epoch: Instant::now(),
        }
    }

    /// Serves `bufferSwitch`: `half` of every buffer is the host's until this
    /// returns. `finished` runs after the outputs are written and before the
    /// buffers can be taken away.
    pub(super) fn buffer_switch(&self, half: i32, finished: impl FnOnce()) {
        let Some(half) = usize::try_from(half).ok().filter(|half| *half < 2) else {
            return;
        };
        let Some(mut guard) = attempt(&self.buffers) else {
            return;
        };
        let Some(buffers) = guard.as_mut() else {
            return;
        };
        if buffers.served.replace(half) == Some(half) {
            return;
        }
        for native in buffers.half(Direction::Output, half) {
            native.fill(0);
        }
        self.run_streams(buffers, half);
        finished();
    }

    /// Runs the captures, then the outputs, so an output can play what this
    /// buffer captured.
    fn run_streams(&self, buffers: &mut NativeBuffers, half: usize) {
        let now = nanos(self.epoch.elapsed());
        for (direction, latency) in [
            (Direction::Input, &self.input_latency),
            (Direction::Output, &self.output_latency),
        ] {
            let latency = latency.load(Ordering::Relaxed);
            for stream in &self.streams {
                // A slot in use elsewhere belongs to a stream that is opening or closing.
                let Some(mut slot) = attempt(stream) else { continue };
                let Some(work) = slot.as_mut() else { continue };
                if work.callback.direction() != direction || !work.state.playing.load(Ordering::Acquire) {
                    continue;
                }
                if self.invalidated() {
                    return;
                }
                if catch_unwind(AssertUnwindSafe(|| work.run(buffers, half, now, latency))).is_err() {
                    self.fail(Notices::PANICKED);
                }
            }
        }
    }

    /// Answers `asioMessage`.
    pub(super) fn message(&self, selector: i32, value: i32) -> i32 {
        match selector {
            selector::SELECTOR_SUPPORTED => i32::from(matches!(
                value,
                selector::SELECTOR_SUPPORTED..=selector::SUPPORTS_TIME_INFO | selector::OVERLOAD
            )),
            selector::ENGINE_VERSION => HOST_VERSION,
            selector::RESET_REQUEST => self.request(Notices::RESET),
            selector::RESYNC_REQUEST => self.request(Notices::RESYNC),
            selector::LATENCIES_CHANGED => self.request(Notices::LATENCIES),
            selector::OVERLOAD => self.request(Notices::OVERLOAD),
            selector::BUFFER_SIZE_CHANGE => {
                self.stop_for(Notices::BUFFER_SIZE);
                1
            }
            selector::SUPPORTS_TIME_INFO => 1,
            _ => 0,
        }
    }

    /// Serves `sampleRateDidChange`. Drivers also report the rate they were
    /// just given, and 0 when they lose their clock.
    pub(super) fn sample_rate_changed(&self, rate: f64) {
        let current = f64::from(self.sample_rate.load(Ordering::Relaxed));
        if !rate.is_finite() || (rate - current).abs() >= 1.0 {
            self.stop_for(Notices::SAMPLE_RATE);
        }
    }

    /// Leaves a request for the notice thread; the streams play on until it acts.
    fn request(&self, notice: Notices) -> i32 {
        if self.state.load(Ordering::Acquire) == RUNNING {
            self.post(notice);
        }
        1
    }

    /// Stops every callback now: what the streams were built for is gone.
    fn stop_for(&self, notice: Notices) {
        let stopped = self
            .state
            .compare_exchange(RUNNING, INVALID, Ordering::AcqRel, Ordering::Acquire);
        if stopped.is_ok() {
            self.post(notice);
        }
    }

    fn post(&self, notice: Notices) {
        self.notices.fetch_or(notice.bits(), Ordering::AcqRel);
        if let Some(listener) = self.listener.get() {
            listener.unpark();
        }
    }

    pub(super) fn take_notices(&self) -> Notices {
        Notices::from_bits_retain(self.notices.swap(0, Ordering::AcqRel))
    }

    /// Whether a notice thread listens; `set_listener` gives it one.
    pub(super) fn has_listener(&self) -> bool {
        self.listener.get().is_some()
    }

    pub(super) fn set_listener(&self, listener: Thread) {
        self.listener.get_or_init(|| listener);
    }

    /// Wakes the notice thread with nothing to act on.
    pub(super) fn wake_listener(&self) {
        self.post(Notices::empty());
    }

    pub(super) fn invalidated(&self) -> bool {
        self.state.load(Ordering::Acquire) == INVALID
    }

    pub(super) fn invalidate(&self) {
        self.state.store(INVALID, Ordering::Release);
    }

    /// Invalidates the streams, whatever the driver is doing, and has their
    /// owners told why.
    pub(super) fn fail(&self, notice: Notices) {
        self.invalidate();
        self.post(notice);
    }

    /// Starts listening to the driver, which runs at `sample_rate`. Streams
    /// that failed while it started stay invalid.
    pub(super) fn listen(&self, sample_rate: SampleRate) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        let _ = self
            .state
            .compare_exchange(DEAF, RUNNING, Ordering::AcqRel, Ordering::Acquire);
    }

    /// Ignores the driver while it restarts. False when the streams are invalid.
    pub(super) fn ignore(&self) -> bool {
        self.state
            .compare_exchange(RUNNING, DEAF, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Forgets the driver and what it asked for.
    pub(super) fn close(&self) {
        self.state.store(DEAF, Ordering::Release);
        self.notices.store(0, Ordering::Release);
    }

    pub(super) fn set_latencies(&self, input: Duration, output: Duration) {
        self.input_latency.store(nanos(input), Ordering::Relaxed);
        self.output_latency.store(nanos(output), Ordering::Relaxed);
    }

    /// Gives the callback thread the driver's buffers, or takes them away. The
    /// callback thread is done with the old ones when this returns.
    pub(super) fn set_buffers(&self, buffers: Option<NativeBuffers>) {
        *wait(&self.buffers) = buffers;
    }

    pub(super) fn add_stream(&self, slot: usize, work: StreamWork) {
        *wait(&self.streams[slot]) = Some(work);
    }

    /// Takes a stream away. Its callback is not running when this returns.
    pub(super) fn remove_stream(&self, slot: usize) -> Option<StreamWork> {
        wait(&self.streams[slot]).take()
    }

    pub(super) fn now(&self) -> StreamInstant {
        StreamInstant::from_nanos(nanos(self.epoch.elapsed()))
    }
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

/// Locks from a thread that may wait. Nothing panics while it holds one of
/// these locks, so a poisoned one still guards whole data.
pub(super) fn wait<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Locks from the callback thread, which never waits.
fn attempt<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(guard)) => Some(guard.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

#[cfg(test)]
#[path = "../../tests/backend/asio/realtime.rs"]
mod tests;
