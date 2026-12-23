//! The loaded driver and the streams that share it.
//!
//! ASIO runs one driver at a time in a process, with one buffer size, one rate
//! and one set of buffers for input and output. [`Registry`] is the only owner
//! of that driver: opening a stream loads it or joins it, and closing the last
//! stream unloads it.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use cpal::{Error, ErrorKind, FrameCount, SampleFormat, SampleRate, StreamConfig, StreamInstant};

use super::buffer::BufferSizes;
use super::realtime::{
    ChannelPointers, DataCallback, Direction, ErrorCallback, MAX_STREAMS, NativeBuffers, Notices, Realtime,
    StreamState, StreamWork, wait,
};
use super::sample::NativeSample;

/// Rates a driver is asked about.
const COMMON_RATES: [SampleRate; 19] = [
    5_512, 8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 64_000, 88_200, 96_000, 176_400,
    192_000, 352_800, 384_000, 705_600, 768_000,
];

/// The rate assumed of a driver that reports none, as one without a clock does.
const USUAL_RATE: SampleRate = 48_000;

/// Where drivers come from.
pub(super) trait DriverSource: Send + Sync + 'static {
    type Driver: Driver;

    fn names(&self) -> Result<Vec<String>, Error>;

    /// Loads and initializes a driver. Dropping it unloads it.
    fn load(&self, name: &str) -> Result<Self::Driver, Error>;
}

/// A loaded driver, with the numbers it gives as it gives them.
pub(super) trait Driver: Send + 'static {
    /// Input and output channels.
    fn channels(&self) -> Result<(i32, i32), Error>;
    /// The `ASIOSampleType` of a channel.
    fn sample_code(&self, direction: Direction, channel: u16) -> Result<i32, Error>;
    /// Smallest, largest and preferred size, and the granularity between them.
    fn buffer_sizes(&self) -> Result<[i32; 4], Error>;
    fn supports_rate(&self, rate: SampleRate) -> bool;
    fn rate(&self) -> Result<f64, Error>;
    fn set_rate(&self, rate: SampleRate) -> Result<(), Error>;
    /// Frames between the hardware and a callback, for input and output.
    fn latencies(&self) -> Result<(i32, i32), Error>;

    /// Makes buffers for the first channels of each direction. They stay valid
    /// until `dispose_buffers`, or until the driver is dropped.
    fn create_buffers(&self, inputs: u16, outputs: u16, frames: FrameCount) -> Result<ChannelPointers, Error>;
    fn dispose_buffers(&self) -> Result<(), Error>;
    fn start(&self) -> Result<(), Error>;
    fn stop(&self) -> Result<(), Error>;
}

/// The channels of one direction that share the first one's layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Side {
    pub(super) channels: u16,
    pub(super) sample: Option<NativeSample>,
}

/// What a driver offers.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DriverInfo {
    input: Side,
    output: Side,
    pub(super) sizes: BufferSizes,
    pub(super) rates: Vec<SampleRate>,
    pub(super) rate: SampleRate,
}

impl DriverInfo {
    fn probe(driver: &impl Driver) -> Result<Self, Error> {
        let (inputs, outputs) = driver.channels()?;
        let mut rates: Vec<_> = COMMON_RATES
            .into_iter()
            .filter(|rate| driver.supports_rate(*rate))
            .collect();
        let rate = match driver.rate().ok().and_then(whole_rate) {
            Some(rate) => rate,
            _ if rates.contains(&USUAL_RATE) => USUAL_RATE,
            _ => *rates.first().ok_or_else(|| {
                Error::with_message(ErrorKind::UnsupportedConfig, "The ASIO driver offers no sample rate")
            })?,
        };
        if let Err(place) = rates.binary_search(&rate) {
            rates.insert(place, rate);
        }
        Ok(Self {
            input: probe_side(driver, Direction::Input, inputs)?,
            output: probe_side(driver, Direction::Output, outputs)?,
            sizes: probe_sizes(driver)?,
            rates,
            rate,
        })
    }

    pub(super) const fn side(&self, direction: Direction) -> Side {
        match direction {
            Direction::Input => self.input,
            Direction::Output => self.output,
        }
    }
}

fn probe_side(driver: &impl Driver, direction: Direction, count: i32) -> Result<Side, Error> {
    let count = u16::try_from(count.max(0)).unwrap_or(u16::MAX);
    if count == 0 {
        return Ok(Side::default());
    }
    let Some(sample) = NativeSample::from_code(driver.sample_code(direction, 0)?) else {
        return Ok(Side::default());
    };
    let same = |channel: &u16| {
        driver
            .sample_code(direction, *channel)
            .is_ok_and(|code| NativeSample::from_code(code) == Some(sample))
    };
    let channels = (1..count).find(|channel| !same(channel)).unwrap_or(count);
    Ok(Side {
        channels,
        sample: Some(sample),
    })
}

fn probe_sizes(driver: &impl Driver) -> Result<BufferSizes, Error> {
    let [min, max, preferred, granularity] = driver.buffer_sizes()?;
    BufferSizes::from_driver(min, max, preferred, granularity)
        .ok_or_else(|| Error::with_message(ErrorKind::UnsupportedConfig, "The ASIO driver offers no buffer size"))
}

fn whole_rate(rate: f64) -> Option<SampleRate> {
    let whole = rate.round();
    (whole >= 1.0 && whole <= f64::from(SampleRate::MAX)).then_some(whole as SampleRate)
}

/// How the driver runs: one rate and size for every stream, and buffers for
/// the widest stream of each direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    rate: SampleRate,
    frames: FrameCount,
    inputs: u16,
    outputs: u16,
}

struct Session<D> {
    /// Tells this load of a driver from a later one.
    id: u64,
    name: Arc<str>,
    info: Arc<DriverInfo>,
    run: Option<Run>,
    streams: [Option<Arc<StreamState>>; MAX_STREAMS],
    driver: D,
}

struct Control<D> {
    session: Option<Session<D>>,
    /// What drivers offered when last loaded, to list them while another runs.
    seen: BTreeMap<Arc<str>, Arc<DriverInfo>>,
    loads: u64,
}

/// An opened stream's place in the session.
pub(super) struct OpenStream {
    slot: usize,
    pub(super) state: Arc<StreamState>,
    pub(super) frames: FrameCount,
}

pub(super) struct Registry<S: DriverSource> {
    source: S,
    pub(super) realtime: Realtime,
    control: Mutex<Control<S::Driver>>,
    /// How long a driver may keep changing before its streams are told.
    settle: Duration,
}

impl<S: DriverSource> Registry<S> {
    pub(super) fn new(source: S, settle: Duration) -> Arc<Self> {
        Arc::new(Self {
            source,
            realtime: Realtime::new(),
            control: Mutex::new(Control {
                session: None,
                seen: BTreeMap::new(),
                loads: 0,
            }),
            settle,
        })
    }

    /// The installed drivers. Two under one name cannot be told apart by id,
    /// so only the first is listed.
    pub(super) fn names(&self) -> Result<Vec<String>, Error> {
        let mut names: Vec<String> = Vec::new();
        for name in self.source.names()? {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Ok(names)
    }

    /// What a driver offers, or `None` when it cannot be used. Only one driver
    /// can be loaded, so while one runs the others answer from their last load.
    pub(super) fn info(&self, name: &str) -> Option<(Arc<str>, Arc<DriverInfo>)> {
        let mut control = wait(&self.control);
        if let Some(session) = &control.session {
            if *session.name == *name {
                return Some((session.name.clone(), session.info.clone()));
            }
            return control
                .seen
                .get_key_value(name)
                .map(|(name, info)| (name.clone(), info.clone()));
        }
        match self.source.load(name).and_then(|driver| DriverInfo::probe(&driver)) {
            Ok(info) => {
                let (name, info) = (Arc::<str>::from(name), Arc::new(info));
                control.seen.insert(name.clone(), info.clone());
                Some((name, info))
            }
            Err(_) => {
                control.seen.remove(name);
                None
            }
        }
    }

    /// The running driver, when it has channels in `direction`.
    pub(super) fn active(&self, direction: Direction) -> Option<(Arc<str>, Arc<DriverInfo>)> {
        let control = wait(&self.control);
        let session = control.session.as_ref()?;
        (session.info.side(direction).channels > 0).then(|| (session.name.clone(), session.info.clone()))
    }

    /// The rate and buffer size every stream of a driver has to share, while it runs.
    pub(super) fn shared(&self, name: &str) -> Option<(SampleRate, FrameCount)> {
        let control = wait(&self.control);
        let session = control.session.as_ref().filter(|session| *session.name == *name)?;
        session.run.map(|run| (run.rate, run.frames))
    }

    /// Opens a paused stream, loading its driver if none runs.
    pub(super) fn open(
        self: &Arc<Self>,
        name: &Arc<str>,
        config: StreamConfig,
        format: SampleFormat,
        callback: DataCallback,
        on_error: ErrorCallback,
    ) -> Result<OpenStream, Error> {
        if config.channels == 0 || config.sample_rate == 0 || config.buffer_size == cpal::BufferSize::Fixed(0) {
            return Err(Error::with_message(
                ErrorKind::InvalidInput,
                "A stream needs a channel, a sample rate and a buffer",
            ));
        }
        let mut guard = wait(&self.control);
        let control = &mut *guard;
        self.valid()?;
        self.start_listener()?;
        let session = match &mut control.session {
            Some(session) if session.name == *name => session,
            Some(session) => {
                return Err(Error::with_message(
                    ErrorKind::DeviceBusy,
                    format!(
                        "The ASIO driver {:?} is in use, and only one can be loaded",
                        session.name
                    ),
                ));
            }
            vacant => {
                let driver = self.source.load(name)?;
                let info = Arc::new(DriverInfo::probe(&driver)?);
                control.seen.insert(name.clone(), info.clone());
                control.loads += 1;
                vacant.insert(Session {
                    id: control.loads,
                    name: name.clone(),
                    info,
                    run: None,
                    streams: [const { None }; MAX_STREAMS],
                    driver,
                })
            }
        };
        let opened = session.attach(&self.realtime, config, format, callback, on_error);
        self.unload_unused(control);
        opened
    }

    /// Closes a stream. Its callbacks are not running when this returns.
    pub(super) fn close(&self, stream: &OpenStream) {
        stream.state.playing.store(false, Ordering::Release);
        stream.state.closed.store(true, Ordering::Release);
        let mut control = wait(&self.control);
        let work = self.realtime.remove_stream(stream.slot);
        if let Some(session) = &mut control.session {
            session.streams[stream.slot] = None;
        }
        self.unload_unused(&mut control);
        drop(control);
        // The owner's callback may do anything when dropped, so no lock is held.
        drop(work);
    }

    fn unload_unused(&self, control: &mut Control<S::Driver>) {
        let unused = |session: &mut Session<S::Driver>| session.streams.iter().all(Option::is_none);
        if let Some(mut session) = control.session.take_if(unused) {
            session.halt(&self.realtime);
            drop(session);
            self.realtime.close();
        }
    }

    /// Fails while streams that need a rebuild are still open.
    pub(super) fn valid(&self) -> Result<(), Error> {
        if self.realtime.invalidated() {
            return Err(Error::new(ErrorKind::StreamInvalidated));
        }
        Ok(())
    }

    pub(super) fn now(&self) -> StreamInstant {
        self.realtime.now()
    }

    fn start_listener(self: &Arc<Self>) -> Result<(), Error> {
        if self.realtime.has_listener() {
            return Ok(());
        }
        let registry = Arc::downgrade(self);
        let listener = std::thread::Builder::new()
            .name("asio-notices".into())
            .spawn(move || listen(&registry))
            .map_err(|error| Error::with_message(ErrorKind::ResourceExhausted, error.to_string()))?;
        self.realtime.set_listener(listener.thread().clone());
        Ok(())
    }

    /// Acts on what the driver asked for. Returns the session that has to be
    /// rebuilt and why, if one has.
    fn serve_notices(&self) -> Option<(u64, &'static str)> {
        let control = wait(&self.control);
        // Taken under the lock, so they are of the session they are matched with.
        let notices = self.realtime.take_notices();
        let session = control.session.as_ref()?;
        if notices.contains(Notices::LATENCIES) {
            session.update_latencies(&self.realtime);
        }
        let invalid = notices.invalidation().map(|reason| (session.id, reason));
        if notices.contains(Notices::OVERLOAD) {
            let playing: Vec<_> = session.streams.iter().flatten().cloned().collect();
            drop(control);
            for stream in playing {
                if stream.playing.load(Ordering::Acquire) {
                    stream.report(Error::with_message(ErrorKind::Xrun, "The ASIO driver was overloaded"));
                }
            }
        }
        invalid
    }

    /// Ends every stream of a session, unless it has been closed.
    fn invalidate(&self, id: u64, reason: &'static str) {
        let control = wait(&self.control);
        let Some(session) = control.session.as_ref().filter(|session| session.id == id) else {
            return;
        };
        self.realtime.invalidate();
        let streams: Vec<_> = session.streams.iter().flatten().cloned().collect();
        drop(control);
        for stream in streams {
            stream.report(Error::with_message(ErrorKind::StreamInvalidated, reason));
        }
    }
}

impl<S: DriverSource> Drop for Registry<S> {
    fn drop(&mut self) {
        self.realtime.wake_listener();
    }
}

/// The notice thread. It outlives sessions, because a driver can call back at
/// any time, and ends with the registry.
fn listen<S: DriverSource>(registry: &Weak<Registry<S>>) {
    let mut pending: Option<(Instant, u64, &'static str)> = None;
    loop {
        match pending {
            None => std::thread::park(),
            Some((due, ..)) => std::thread::park_timeout(due.saturating_duration_since(Instant::now())),
        }
        let Some(registry) = registry.upgrade() else {
            return;
        };
        if let Some((id, reason)) = registry.serve_notices()
            && pending.is_none_or(|(_, waiting, _)| waiting != id)
        {
            pending = Some((Instant::now() + registry.settle, id, reason));
        }
        if let Some((_, id, reason)) = pending.take_if(|(due, ..)| *due <= Instant::now()) {
            registry.invalidate(id, reason);
        }
    }
}

impl<D: Driver> Session<D> {
    fn attach(
        &mut self,
        realtime: &Realtime,
        config: StreamConfig,
        format: SampleFormat,
        callback: DataCallback,
        on_error: ErrorCallback,
    ) -> Result<OpenStream, Error> {
        let direction = callback.direction();
        let side = self.info.side(direction);
        let sample = side
            .sample
            .filter(|sample| sample.format() == format && config.channels <= side.channels)
            .ok_or_else(|| {
                Error::with_message(
                    ErrorKind::UnsupportedConfig,
                    format!(
                        "The ASIO driver has no {} channels of {format} samples for {direction:?}",
                        config.channels
                    ),
                )
            })?;
        let slot = self.streams.iter().position(Option::is_none).ok_or_else(|| {
            Error::with_message(
                ErrorKind::ResourceExhausted,
                format!("The ASIO driver already carries {MAX_STREAMS} streams"),
            )
        })?;
        let run = self.run_for(direction, config)?;
        if self.run != Some(run) {
            self.reconfigure(realtime, run)?;
        }
        let state = Arc::new(StreamState::new(on_error));
        let work = StreamWork::new(callback, state.clone(), sample, config.channels, run.frames);
        realtime.add_stream(slot, work);
        self.streams[slot] = Some(state.clone());
        Ok(OpenStream {
            slot,
            state,
            frames: run.frames,
        })
    }

    /// The run that carries the open streams and one more.
    fn run_for(&self, direction: Direction, config: StreamConfig) -> Result<Run, Error> {
        let (frames, inputs, outputs) = match self.run {
            Some(run) if run.rate == config.sample_rate => (
                self.info.sizes.choose(config.buffer_size, Some(run.frames))?,
                run.inputs,
                run.outputs,
            ),
            Some(run) => {
                return Err(Error::with_message(
                    ErrorKind::UnsupportedConfig,
                    format!(
                        "The ASIO driver is running at {} Hz and cannot also run at {}",
                        run.rate, config.sample_rate
                    ),
                ));
            }
            None => {
                self.set_rate(config.sample_rate)?;
                // The sizes on offer can depend on the rate.
                let sizes = probe_sizes(&self.driver)?;
                (sizes.choose(config.buffer_size, None)?, 0, 0)
            }
        };
        let widest = |open: u16, wanted: Direction| {
            if direction == wanted {
                open.max(config.channels)
            } else {
                open
            }
        };
        Ok(Run {
            rate: config.sample_rate,
            frames,
            inputs: widest(inputs, Direction::Input),
            outputs: widest(outputs, Direction::Output),
        })
    }

    fn set_rate(&self, rate: SampleRate) -> Result<(), Error> {
        if self.driver.rate().ok().and_then(whole_rate) == Some(rate) {
            return Ok(());
        }
        if !self.driver.supports_rate(rate) {
            return Err(Error::with_message(
                ErrorKind::UnsupportedConfig,
                format!("The ASIO driver does not run at {rate} Hz"),
            ));
        }
        self.driver.set_rate(rate)
    }

    /// Makes the driver run as `next`. A driver takes new buffers only while
    /// stopped, so the open streams pause for it; when it refuses, they get
    /// their own buffers back or are invalidated.
    fn reconfigure(&mut self, realtime: &Realtime, next: Run) -> Result<(), Error> {
        let previous = self.run;
        if previous.is_some() && !realtime.ignore() {
            return Err(Error::new(ErrorKind::StreamInvalidated));
        }
        self.halt(realtime);
        let refused = match self.start(realtime, next) {
            Ok(()) => return Ok(()),
            Err(refused) => refused,
        };
        if let Some(previous) = previous
            && self.start(realtime, previous).is_err()
        {
            realtime.fail(Notices::LOST);
        }
        Err(refused)
    }

    fn start(&mut self, realtime: &Realtime, run: Run) -> Result<(), Error> {
        let pointers = self.driver.create_buffers(run.inputs, run.outputs, run.frames)?;
        let input = (run.inputs, self.info.input.sample);
        let output = (run.outputs, self.info.output.sample);
        // SAFETY: the driver made these buffers for `inputs` channels, then
        // `outputs` channels, of `frames` samples, and keeps them until they
        // are disposed of, which only happens after `realtime` gave them back.
        // `probe_side` read the layout every one of these channels has.
        let buffers = unsafe { NativeBuffers::new(&pointers, input, output, run.frames) };
        self.run = Some(run);
        let started = match buffers {
            Some(buffers) => {
                self.update_latencies(realtime);
                realtime.set_buffers(Some(buffers));
                self.driver.start()
            }
            None => Err(Error::with_message(
                ErrorKind::BackendError,
                "The ASIO driver made no buffer for a channel",
            )),
        };
        match started {
            Ok(()) => realtime.listen(run.rate),
            Err(_) => self.halt(realtime),
        }
        started
    }

    /// Stops the driver and gives its buffers back. A driver that fails to do
    /// either also refuses the next start, which reports it.
    fn halt(&mut self, realtime: &Realtime) {
        if self.run.take().is_some() {
            let _ = self.driver.stop();
            realtime.set_buffers(None);
            let _ = self.driver.dispose_buffers();
        }
    }

    fn update_latencies(&self, realtime: &Realtime) {
        let (Some(run), Ok((input, output))) = (self.run, self.driver.latencies()) else {
            return;
        };
        let time = |frames: i32| Duration::from_secs_f64(f64::from(frames.max(0)) / f64::from(run.rate));
        realtime.set_latencies(time(input), time(output));
    }
}

#[cfg(test)]
#[path = "../../tests/backend/asio/session.rs"]
mod tests;
