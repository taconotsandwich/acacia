use super::*;
use crate::midi::MidiDirection;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{MidiMessageEvent, MidiPort, MidiPortDeviceState};

#[cfg(feature = "test-support")]
pub mod access;

#[cfg(not(feature = "test-support"))]
mod access;

#[cfg(feature = "test-support")]
pub mod message;

#[cfg(not(feature = "test-support"))]
mod message;

#[cfg(feature = "test-support")]
pub mod port;

#[cfg(not(feature = "test-support"))]
mod port;
pub(crate) use access::{access_status, request_access};

fn error(value: JsValue) -> AudioError {
    let text = value
        .dyn_ref::<web_sys::DomException>()
        .map(|error| format!("{}: {}", error.name(), error.message()))
        .or_else(|| value.as_string())
        .unwrap_or_else(|| format!("{value:?}"));
    AudioError::Device(format!("Web MIDI: {text}"))
}

fn info(port: &MidiPort, direction: MidiDirection) -> MidiPortInfo {
    MidiPortInfo {
        id: port.id(),
        name: port.name().unwrap_or_else(|| port.id()),
        direction,
    }
}

fn list(
    values: js_sys::Iterator,
    direction: MidiDirection,
) -> Result<Vec<MidiPortInfo>, AudioError> {
    let mut ports = Vec::new();
    for item in values {
        let port = item.map_err(error)?.dyn_into::<MidiPort>().map_err(error)?;
        if port.state() == MidiPortDeviceState::Connected {
            ports.push(info(&port, direction));
        }
    }
    Ok(ports)
}

pub(crate) fn inputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    list(access::get()?.inputs().values(), MidiDirection::Input)
}

pub(crate) fn outputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    list(access::get()?.outputs().values(), MidiDirection::Output)
}

pub(crate) struct Input {
    lease: Rc<port::Lease>,
    callback: Closure<dyn FnMut(MidiMessageEvent)>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Input {
    pub fn ready(&self) -> Result<bool, AudioError> {
        self.lease.ready()
    }
    pub fn close(self) {}
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.lease.port.remove_event_listener_with_callback(
            "midimessage",
            self.callback.as_ref().unchecked_ref(),
        );
    }
}

pub(crate) fn open_input(
    memory: &AudioMemory,
    id: &str,
    producer: Producer,
) -> Result<(MidiPortInfo, Input), AudioError> {
    let storage = memory.reserve(
        AudioMemoryCategory::Dsp,
        size_of::<message::Receiver>() as u64,
    )?;
    let port = access::get()?
        .inputs()
        .get(id)
        .ok_or_else(|| AudioError::DeviceLost(format!("MIDI input {id}")))?;
    let info = info(&port, MidiDirection::Input);
    let lease = port::Lease::open(memory, port.into())?;
    let mut receiver = message::Receiver {
        lease: lease.clone(),
        producer,
    };
    let callback = Closure::wrap(
        Box::new(move |event: MidiMessageEvent| receiver.receive(event))
            as Box<dyn FnMut(MidiMessageEvent)>,
    );
    lease
        .port
        .add_event_listener_with_callback("midimessage", callback.as_ref().unchecked_ref())
        .map_err(error)?;
    Ok((
        info,
        Input {
            lease,
            callback,
            _storage: storage,
        },
    ))
}

struct WebOutput {
    lease: Rc<port::Lease>,
    storage: acacia_audio_core::memory::MemoryReservation,
}

impl Output for WebOutput {
    fn ready(&self) -> Result<bool, AudioError> {
        self.lease.ready()
    }
    fn send(&mut self, bytes: &[u8]) -> Result<(), AudioError> {
        if !self.lease.ready()? {
            return Err(AudioError::Device("MIDI port is still opening".into()));
        }
        let output: &web_sys::MidiOutput = self.lease.port.unchecked_ref();
        let _transfer = self.storage.reserve_additional(bytes.len() as u64)?;
        output.send(&js_sys::Uint8Array::from(bytes)).map_err(error)
    }
}

pub(crate) fn open_output(
    memory: &AudioMemory,
    id: &str,
) -> Result<(MidiPortInfo, OutputSink), AudioError> {
    let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<WebOutput>() as u64)?;
    let port = access::get()?
        .outputs()
        .get(id)
        .ok_or_else(|| AudioError::DeviceLost(format!("MIDI output {id}")))?;
    let info = info(&port, MidiDirection::Output);
    Ok((
        info,
        Box::new(WebOutput {
            lease: port::Lease::open(memory, port.into())?,
            storage,
        }),
    ))
}
