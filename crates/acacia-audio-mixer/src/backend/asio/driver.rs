//! Real ASIO drivers, through `azo`.
//!
//! A driver is a COM object of a single-threaded apartment, so each loaded one
//! lives on a thread of its own that runs every call to it and pumps the
//! window messages it relies on. Its audio callbacks arrive on a thread the
//! driver makes and go straight to the [`Realtime`](super::realtime::Realtime).

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use azo::driver::{Driver as _, Metadata, SafeHandle, UnsafeHandle};
use azo::dto::{ChannelId, Granularity};
use azo::sys;
use azo::win::{
    CreateWindowExW, DispatchMessageW, GetMessageW, HWND, HWND_MESSAGE, LPARAM, MSG, PostMessageW, WM_APP, WPARAM,
};
use azo::windows_core::{Interface, w};
use cpal::{Error, ErrorKind, FrameCount, SampleRate};

use super::realtime::{ChannelPointers, Direction};
use super::session::{Driver, DriverSource, Registry};

/// `ERROR_FILE_NOT_FOUND` as an `HRESULT`: no ASIO driver was ever installed.
const NO_REGISTRY_KEY: i32 = 0x8007_0002_u32 as i32;

/// Drivers ask for a reset several times in a row, and one that is loaded
/// again before it is done with the first refuses to start.
const SETTLE: Duration = Duration::from_millis(500);

/// Wakes a driver thread to run its commands.
const WAKE: u32 = WM_APP as u32;

static REGISTRY: OnceLock<Arc<Registry<InstalledDrivers>>> = OnceLock::new();

/// The driver interface to signal finished outputs on, while its buffers exist
/// and it wants the signal.
static OUTPUT_READY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

static CALLBACKS: sys::Callbacks = sys::Callbacks {
    buffer_switch,
    sample_rate_did_change,
    asio_message,
    buffer_switch_time_info,
};

pub(super) fn registry() -> &'static Arc<Registry<InstalledDrivers>> {
    REGISTRY.get_or_init(|| Registry::new(InstalledDrivers, SETTLE))
}

fn switch(half: i32) {
    if let Some(registry) = REGISTRY.get() {
        registry.realtime.buffer_switch(half, signal_output_ready);
    }
}

fn signal_output_ready() {
    let driver = OUTPUT_READY.load(Ordering::Acquire);
    // SAFETY: a pointer here is a live driver interface. It is cleared before
    // the buffers are disposed of, which waits for the callback that calls this.
    if let Some(driver) = unsafe { sys::IIASIORedecl::from_raw_borrowed(&driver) } {
        // SAFETY: ASIO has hosts call this from the buffer callback.
        let _ = unsafe { driver.output_ready() };
    }
}

unsafe extern "system" fn buffer_switch(half: i32, _direct: sys::Bool) {
    switch(half);
}

unsafe extern "system" fn buffer_switch_time_info(
    time: *mut sys::Time,
    half: i32,
    _direct: sys::Bool,
) -> *mut sys::Time {
    switch(half);
    time
}

unsafe extern "system" fn sample_rate_did_change(rate: f64) {
    if let Some(registry) = REGISTRY.get() {
        registry.realtime.sample_rate_changed(rate);
    }
}

unsafe extern "system" fn asio_message(
    selector: sys::MessageSelector,
    value: i32,
    _message: *const c_void,
    _opt: *const f64,
) -> i32 {
    REGISTRY
        .get()
        .map_or(0, |registry| registry.realtime.message(selector.0, value))
}

/// The drivers in the machine's registry, named by their descriptions.
pub(super) struct InstalledDrivers;

impl InstalledDrivers {
    fn installed() -> Result<Vec<Metadata>, Error> {
        match Metadata::enumerate() {
            Ok(drivers) => Ok(drivers),
            Err(error) if error.code().0 == NO_REGISTRY_KEY => Ok(Vec::new()),
            Err(error) => Err(Error::with_message(ErrorKind::BackendError, error.to_string())),
        }
    }
}

impl DriverSource for InstalledDrivers {
    type Driver = DriverThread;

    fn names(&self) -> Result<Vec<String>, Error> {
        Ok(Self::installed()?
            .iter()
            .map(|driver| driver.description.to_string_lossy())
            .collect())
    }

    fn load(&self, name: &str) -> Result<DriverThread, Error> {
        let driver = Self::installed()?
            .into_iter()
            .find(|driver| driver.description.to_string_lossy() == name)
            .ok_or_else(|| {
                Error::with_message(
                    ErrorKind::DeviceNotAvailable,
                    format!("No ASIO driver {name:?} is installed"),
                )
            })?;
        DriverThread::load(driver)
    }
}

type Command = Box<dyn FnOnce(&SafeHandle) + Send>;

/// The window that receives a driver thread's wake messages.
#[derive(Clone, Copy)]
struct Window(HWND);

// SAFETY: other threads only post to the handle, which Windows allows from any.
unsafe impl Send for Window {}

/// A loaded driver on its thread. Dropping it unloads the driver.
pub(super) struct DriverThread {
    commands: Option<Sender<Command>>,
    window: Window,
    thread: Option<JoinHandle<()>>,
}

impl DriverThread {
    fn load(metadata: Metadata) -> Result<Self, Error> {
        let (commands, queue) = mpsc::channel::<Command>();
        let (ready, loaded) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("asio-driver".into())
            .spawn(move || match load_here(&metadata) {
                Ok((window, driver)) => {
                    if ready.send(Ok(window)).is_ok() {
                        serve(&driver, &queue);
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|error| Error::with_message(ErrorKind::ResourceExhausted, error.to_string()))?;
        match loaded.recv().unwrap_or_else(|_| Err(thread_ended())) {
            Ok(window) => Ok(Self {
                commands: Some(commands),
                window,
                thread: Some(thread),
            }),
            Err(error) => {
                let _ = thread.join();
                Err(error)
            }
        }
    }

    /// Runs `command` on the driver's thread and waits for its result.
    fn call<T: Send + 'static>(
        &self,
        command: impl FnOnce(&UnsafeHandle) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let (reply, result) = mpsc::sync_channel(1);
        let command: Command = Box::new(move |driver| {
            // SAFETY: the handle is used only for this call, while `driver` lives.
            let _ = reply.send(command(unsafe { driver.as_unsafe() }));
        });
        let sent = self
            .commands
            .as_ref()
            .is_some_and(|commands| commands.send(command).is_ok());
        if !sent {
            return Err(thread_ended());
        }
        self.wake()?;
        result.recv().unwrap_or_else(|_| Err(thread_ended()))
    }

    fn wake(&self) -> Result<(), Error> {
        // SAFETY: posting to a window whose thread has ended only fails.
        unsafe { PostMessageW(Some(self.window.0), WAKE, WPARAM(0), LPARAM(0)) }
            .ok()
            .map_err(|error| Error::with_message(ErrorKind::BackendError, error.to_string()))
    }
}

impl Drop for DriverThread {
    fn drop(&mut self) {
        self.commands = None;
        // Without the message the thread cannot see that it has to end.
        if self.wake().is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn thread_ended() -> Error {
    Error::with_message(ErrorKind::DeviceNotAvailable, "The ASIO driver's thread ended")
}

/// Loads a driver into this thread's apartment.
fn load_here(metadata: &Metadata) -> Result<(Window, SafeHandle), Error> {
    let driver = SafeHandle::new(&metadata.clsid)
        .map_err(|error| Error::with_message(ErrorKind::DeviceNotAvailable, error.to_string()))?;
    // SAFETY: the handle does not outlive `driver`.
    let raw = unsafe { driver.as_unsafe() };
    // SAFETY: ASIO takes a null window from a host without one.
    if unsafe { raw.0.init(std::ptr::null_mut()) } == sys::Bool::FALSE {
        return Err(Error::with_message(ErrorKind::DeviceNotAvailable, error_message(raw)));
    }
    // SAFETY: every process has the class `STATIC`, and a message-only window
    // needs neither a menu, an instance nor a parameter. It ends with its thread.
    let window = unsafe {
        CreateWindowExW(
            0,
            w!("STATIC"),
            w!("Acacia ASIO"),
            0,
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    if window == HWND::default() {
        return Err(Error::with_message(
            ErrorKind::ResourceExhausted,
            azo::windows_core::Error::from_thread().to_string(),
        ));
    }
    Ok((Window(window), driver))
}

/// Pumps messages and runs commands until the owner lets go of the thread.
fn serve(driver: &SafeHandle, queue: &Receiver<Command>) {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is writable, and every window of the thread is served.
        // A driver that asks the loop to quit does not end it.
        unsafe {
            let _ = GetMessageW(&raw mut message, None, 0, 0);
            DispatchMessageW(&raw const message);
        }
        loop {
            match queue.try_recv() {
                Ok(command) => command(driver),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
    }
}

/// The driver's own words for why it did not initialize.
fn error_message(driver: &UnsafeHandle) -> String {
    let mut message = [0_u8; 128];
    // SAFETY: drivers write at most 124 bytes.
    unsafe { driver.0.get_error_message(message.as_mut_ptr()) };
    let end = message.iter().position(|byte| *byte == 0).unwrap_or(message.len());
    let message = String::from_utf8_lossy(&message[..end]);
    match message.trim() {
        "" => "The ASIO driver did not initialize".into(),
        message => format!("The ASIO driver did not initialize: {message}"),
    }
}

fn driver_error(error: azo::Error) -> Error {
    use sys::ResultCode;
    let (kind, message) = match error.code() {
        ResultCode::NOT_PRESENT => (
            ErrorKind::DeviceNotAvailable,
            "The ASIO hardware is not present or available",
        ),
        ResultCode::HW_MALFUNCTION => (ErrorKind::DeviceNotAvailable, "The ASIO hardware is malfunctioning"),
        ResultCode::INVALID_PARAMETER => (ErrorKind::InvalidInput, "The ASIO driver refused a parameter"),
        ResultCode::INVALID_MODE => (
            ErrorKind::InvalidInput,
            "The ASIO hardware is in a mode that does not allow this",
        ),
        ResultCode::SP_NOT_ADVANCING => (ErrorKind::DeviceBusy, "The ASIO hardware is not running"),
        ResultCode::NO_CLOCK => (
            ErrorKind::UnsupportedConfig,
            "The ASIO driver has no clock for this sample rate",
        ),
        ResultCode::NO_MEMORY => (ErrorKind::ResourceExhausted, "The ASIO driver is out of memory"),
        _ => (ErrorKind::BackendError, "The ASIO driver failed"),
    };
    Error::with_message(kind, format!("{message} ({error})"))
}

impl Driver for DriverThread {
    fn channels(&self) -> Result<(i32, i32), Error> {
        self.call(|driver| {
            let counts = driver.channel_counts().map_err(driver_error)?;
            Ok((counts.in_, counts.out))
        })
    }

    fn sample_code(&self, direction: Direction, channel: u16) -> Result<i32, Error> {
        self.call(move |driver| {
            let mut info = sys::ChannelInfo {
                channel: channel.into(),
                is_input: (direction == Direction::Input).into(),
                is_active: sys::Bool::FALSE,
                channel_group: 0,
                sample_type: sys::SampleType(-1),
                name: [0; 32],
            };
            // SAFETY: `info` names the channel to describe and is writable.
            let code = unsafe { driver.0.get_channel_info(&raw mut info) };
            if code != sys::ResultCode::OK {
                return Err(Error::with_message(
                    ErrorKind::BackendError,
                    format!("The ASIO driver does not describe channel {channel} ({code})"),
                ));
            }
            Ok(info.sample_type.0)
        })
    }

    fn buffer_sizes(&self) -> Result<[i32; 4], Error> {
        self.call(|driver| {
            let sizes = driver.buffer_size().map_err(driver_error)?;
            let granularity = match sizes.granularity {
                None => 0,
                Some(Granularity::Linear { step }) => step.get(),
                Some(Granularity::Exponential) => -1,
            };
            Ok([sizes.min, sizes.max, sizes.preferred, granularity])
        })
    }

    fn supports_rate(&self, rate: SampleRate) -> bool {
        self.call(move |driver| driver.can_sample_rate(rate.into()).map_err(driver_error))
            .is_ok()
    }

    fn rate(&self) -> Result<f64, Error> {
        self.call(|driver| driver.get_sample_rate().map_err(driver_error))
    }

    fn set_rate(&self, rate: SampleRate) -> Result<(), Error> {
        self.call(move |driver| driver.set_sample_rate(rate.into()).map_err(driver_error))
    }

    fn latencies(&self) -> Result<(i32, i32), Error> {
        self.call(|driver| {
            let latencies = driver.latencies().map_err(driver_error)?;
            Ok((latencies.in_, latencies.out))
        })
    }

    fn create_buffers(&self, inputs: u16, outputs: u16, frames: FrameCount) -> Result<ChannelPointers, Error> {
        let frames = i32::try_from(frames)
            .map_err(|_| Error::with_message(ErrorKind::UnsupportedConfig, "The ASIO buffer is too large"))?;
        self.call(move |driver| {
            let side = |input: bool, count: u16| {
                (0..count).map(move |index| ChannelId {
                    input,
                    index: index.into(),
                })
            };
            let channels = side(true, inputs).chain(side(false, outputs));
            // SAFETY: `CALLBACKS` is static, and the session stops using the
            // buffers before it disposes of them.
            let buffers = unsafe { driver.create_buffers(channels, frames, &raw const CALLBACKS) };
            let pointers = buffers
                .map_err(driver_error)?
                .map(|halves| halves.map(<*mut c_void>::cast))
                .collect();
            // The first answer says whether the driver wants the signal.
            let ready = match driver.output_ready() {
                Ok(()) => driver.0.as_raw(),
                Err(_) => std::ptr::null_mut(),
            };
            OUTPUT_READY.store(ready, Ordering::Release);
            Ok(ChannelPointers(pointers))
        })
    }

    fn dispose_buffers(&self) -> Result<(), Error> {
        OUTPUT_READY.store(std::ptr::null_mut(), Ordering::Release);
        self.call(|driver| driver.dispose_buffers().map_err(driver_error))
    }

    fn start(&self) -> Result<(), Error> {
        self.call(|driver| driver.start().map_err(driver_error))
    }

    fn stop(&self) -> Result<(), Error> {
        self.call(|driver| driver.stop().map_err(driver_error))
    }
}
