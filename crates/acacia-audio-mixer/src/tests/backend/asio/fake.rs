//! A machine of made-up ASIO drivers that hand out real buffers.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{Error, ErrorKind, FrameCount, SampleRate, StreamConfig};

use super::host::{Device, Host, Stream};
use super::realtime::{ChannelPointers, Direction};
use super::session::{Driver, DriverSource, Registry};

/// `ASIOSTInt16LSB`, `ASIOSTFloat32LSB` and `ASIOSTFloat64LSB`.
pub(super) const I16: i32 = 16;
pub(super) const F32: i32 = 19;
pub(super) const F64: i32 = 20;

/// Long enough that a test ends before the streams are told.
pub(super) const UNSETTLED: Duration = Duration::from_secs(3600);

/// One installed driver.
#[derive(Clone)]
pub(super) struct Model {
    pub(super) name: &'static str,
    /// The sample type of every channel.
    pub(super) inputs: Vec<i32>,
    pub(super) outputs: Vec<i32>,
    pub(super) sizes: [i32; 4],
    pub(super) rates: Vec<SampleRate>,
    pub(super) rate: f64,
    pub(super) broken: bool,
}

impl Model {
    /// Two channels each way at 48 kHz, 128 to 512 frames in steps of 128.
    pub(super) fn new(name: &'static str, code: i32) -> Self {
        Self {
            name,
            inputs: vec![code; 2],
            outputs: vec![code; 2],
            sizes: [128, 512, 256, 128],
            rates: vec![44_100, 48_000],
            rate: 48_000.0,
            broken: false,
        }
    }
}

type Half = Box<[AtomicU8]>;

#[derive(Default)]
pub(super) struct Machine {
    pub(super) models: Vec<Model>,
    /// Every call that changes what a driver does, in order.
    pub(super) calls: Vec<String>,
    /// How many of the next requests for buffers fail.
    pub(super) failing_creates: usize,
    /// How many of the next starts fail.
    pub(super) failing_starts: usize,
    pub(super) null_buffers: bool,
    pub(super) latencies: (i32, i32),
    loaded: bool,
    inputs: Vec<[Half; 2]>,
    outputs: Vec<[Half; 2]>,
}

pub(super) struct Installed(Arc<Mutex<Machine>>);

pub(super) struct Loaded {
    machine: Arc<Mutex<Machine>>,
    model: usize,
}

impl DriverSource for Installed {
    type Driver = Loaded;

    fn names(&self) -> Result<Vec<String>, Error> {
        let machine = self.0.lock().unwrap();
        Ok(machine.models.iter().map(|model| model.name.into()).collect())
    }

    fn load(&self, name: &str) -> Result<Loaded, Error> {
        let mut machine = self.0.lock().unwrap();
        assert!(!machine.loaded, "{name} is loaded while another driver is");
        machine.calls.push(format!("load {name}"));
        let model = machine
            .models
            .iter()
            .position(|model| model.name == name && !model.broken)
            .ok_or_else(|| Error::new(ErrorKind::DeviceNotAvailable))?;
        machine.loaded = true;
        Ok(Loaded {
            machine: self.0.clone(),
            model,
        })
    }
}

impl Loaded {
    fn machine(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap()
    }

    fn call(&self, call: impl Into<String>) {
        self.machine().calls.push(call.into());
    }

    fn model<T>(&self, read: impl FnOnce(&Model) -> T) -> T {
        read(&self.machine().models[self.model])
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        let mut machine = self.machine();
        machine.loaded = false;
        machine.calls.push("unload".into());
    }
}

impl Driver for Loaded {
    fn channels(&self) -> Result<(i32, i32), Error> {
        self.model(|model| Ok((model.inputs.len() as i32, model.outputs.len() as i32)))
    }

    fn sample_code(&self, direction: Direction, channel: u16) -> Result<i32, Error> {
        self.model(|model| {
            Ok(match direction {
                Direction::Input => model.inputs[usize::from(channel)],
                Direction::Output => model.outputs[usize::from(channel)],
            })
        })
    }

    fn buffer_sizes(&self) -> Result<[i32; 4], Error> {
        self.model(|model| Ok(model.sizes))
    }

    fn supports_rate(&self, rate: SampleRate) -> bool {
        self.model(|model| model.rates.contains(&rate))
    }

    fn rate(&self) -> Result<f64, Error> {
        self.model(|model| Ok(model.rate))
    }

    fn set_rate(&self, rate: SampleRate) -> Result<(), Error> {
        self.call(format!("rate {rate}"));
        let model = self.model;
        self.machine().models[model].rate = rate.into();
        Ok(())
    }

    fn latencies(&self) -> Result<(i32, i32), Error> {
        Ok(self.machine().latencies)
    }

    fn create_buffers(&self, inputs: u16, outputs: u16, frames: FrameCount) -> Result<ChannelPointers, Error> {
        self.call(format!("create {inputs}+{outputs}x{frames}"));
        let make = |count: u16| -> Vec<[Half; 2]> {
            let half = || (0..frames as usize * 8).map(|_| AtomicU8::new(0xAA)).collect();
            (0..count).map(|_| [half(), half()]).collect()
        };
        let mut machine = self.machine();
        if machine.failing_creates > 0 {
            machine.failing_creates -= 1;
            return Err(Error::new(ErrorKind::BackendError));
        }
        machine.inputs = make(inputs);
        machine.outputs = make(outputs);
        let null = machine.null_buffers;
        let channels = machine.inputs.iter().chain(&machine.outputs);
        let pointer = |half: &Half| match null {
            true => std::ptr::null_mut(),
            false => half.as_ptr().cast_mut().cast(),
        };
        Ok(ChannelPointers(
            channels
                .map(|[first, second]| [pointer(first), pointer(second)])
                .collect(),
        ))
    }

    fn dispose_buffers(&self) -> Result<(), Error> {
        self.call("dispose");
        let mut machine = self.machine();
        machine.inputs.clear();
        machine.outputs.clear();
        Ok(())
    }

    fn start(&self) -> Result<(), Error> {
        self.call("start");
        let mut machine = self.machine();
        if machine.failing_starts > 0 {
            machine.failing_starts -= 1;
            return Err(Error::new(ErrorKind::BackendError));
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), Error> {
        self.call("stop");
        Ok(())
    }
}

/// The host under test and the machine it runs on.
pub(super) struct Rig {
    machine: Arc<Mutex<Machine>>,
    pub(super) registry: Arc<Registry<Installed>>,
}

impl Rig {
    pub(super) fn new(settle: Duration, models: impl IntoIterator<Item = Model>) -> Self {
        let machine = Arc::new(Mutex::new(Machine {
            models: models.into_iter().collect(),
            ..Default::default()
        }));
        Self {
            registry: Registry::new(Installed(machine.clone()), settle),
            machine,
        }
    }

    pub(super) fn machine(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap()
    }

    /// The driver calls since the last look.
    pub(super) fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.machine().calls)
    }

    pub(super) fn host(&self) -> Host<Installed> {
        Host::new(self.registry.clone(), cpal::default_host().id())
    }

    pub(super) fn names(&self) -> Vec<String> {
        let devices = self.host().devices().unwrap();
        devices.map(|device| device.to_string()).collect()
    }

    pub(super) fn device(&self, name: &str) -> Device<Installed> {
        let mut devices = self.host().devices().unwrap();
        devices.find(|device| device.to_string() == name).unwrap()
    }

    /// Has the driver call back for one half of its buffers.
    pub(super) fn switch(&self, half: i32) {
        self.registry.realtime.buffer_switch(half, || {});
    }

    pub(super) fn message(&self, selector: i32) -> i32 {
        self.registry.realtime.message(selector, 0)
    }

    /// Puts samples in one half of an input channel.
    pub(super) fn capture(&self, channel: usize, half: usize, samples: &[u8]) {
        let machine = self.machine();
        for (byte, sample) in machine.inputs[channel][half].iter().zip(samples) {
            byte.store(*sample, Ordering::Relaxed);
        }
    }

    /// The first `N` bytes of one half of an output channel.
    pub(super) fn played<const N: usize>(&self, channel: usize, half: usize) -> [u8; N] {
        let machine = self.machine();
        std::array::from_fn(|byte| machine.outputs[channel][half][byte].load(Ordering::Relaxed))
    }
}

/// What a test's error callback was told.
pub(super) type Errors = std::sync::mpsc::Receiver<ErrorKind>;

pub(super) const fn config(channels: u16, sample_rate: SampleRate, buffer_size: cpal::BufferSize) -> StreamConfig {
    StreamConfig {
        channels,
        sample_rate,
        buffer_size,
    }
}

pub(super) const STEREO: StreamConfig = config(2, 48_000, cpal::BufferSize::Default);

/// Opens an output that plays `value` on every channel.
pub(super) fn play<T: cpal::SizedSample + Send + 'static>(
    device: &Device<Installed>,
    config: StreamConfig,
    value: T,
) -> Result<(Stream<Installed>, Errors), Error> {
    let (errors, told) = std::sync::mpsc::channel();
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &_| data.fill(value),
        move |error: Error| {
            let _ = errors.send(error.kind());
        },
        None,
    )?;
    Ok((stream, told))
}

/// The last buffer an input was given.
pub(super) type Heard<T> = Arc<Mutex<Vec<T>>>;

/// Opens an input that keeps what it hears.
pub(super) fn record<T: cpal::SizedSample + Send + 'static>(
    device: &Device<Installed>,
    config: StreamConfig,
) -> Result<(Stream<Installed>, Errors, Heard<T>), Error> {
    let (errors, told) = std::sync::mpsc::channel();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = heard.clone();
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let mut heard = sink.lock().unwrap();
            heard.clear();
            heard.extend_from_slice(data);
        },
        move |error: Error| {
            let _ = errors.send(error.kind());
        },
        None,
    )?;
    Ok((stream, told, heard))
}

pub(super) fn refusal<T>(result: Result<T, Error>) -> ErrorKind {
    result.err().map(|error| error.kind()).unwrap()
}
