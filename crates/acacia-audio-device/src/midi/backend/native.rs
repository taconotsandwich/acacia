use super::*;
use crate::midi::MidiDirection;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::memory::AudioMemoryInternal;

pub(crate) fn access_status() -> MidiAccessStatus {
    MidiAccessStatus {
        state: MidiAccessState::Granted,
        sysex_enabled: true,
        last_error: None,
    }
}

pub(crate) fn request_access(_: bool) -> Result<(), AudioError> {
    Ok(())
}

fn error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Device(format!("MIDI: {error}"))
}

pub(crate) fn inputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    let midi = midir::MidiInput::new("Acacia MIDI enumeration").map_err(error)?;
    midi.ports()
        .iter()
        .map(|port| {
            Ok(MidiPortInfo {
                id: port.id(),
                name: midi.port_name(port).map_err(error)?,
                direction: MidiDirection::Input,
            })
        })
        .collect()
}

pub(crate) fn outputs() -> Result<Vec<MidiPortInfo>, AudioError> {
    let midi = midir::MidiOutput::new("Acacia MIDI enumeration").map_err(error)?;
    midi.ports()
        .iter()
        .map(|port| {
            Ok(MidiPortInfo {
                id: port.id(),
                name: midi.port_name(port).map_err(error)?,
                direction: MidiDirection::Output,
            })
        })
        .collect()
}

struct Context {
    producer: Producer,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Context {
    test_access! {
        fn new(memory: &AudioMemory, producer: Producer) -> Result<Self, AudioError> {
            let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
            Ok(Self {
                producer,
                _storage: storage,
            })
        }
    }
}

pub(crate) struct Input(Option<midir::MidiInputConnection<Context>>);

impl Input {
    pub fn ready(&self) -> Result<bool, AudioError> {
        Ok(self.0.is_some())
    }
    pub fn close(mut self) {
        if let Some(connection) = self.0.take() {
            connection.close();
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if let Some(connection) = self.0.take() {
            connection.close();
        }
    }
}

pub(crate) fn open_input(
    memory: &AudioMemory,
    id: &str,
    producer: Producer,
) -> Result<(MidiPortInfo, Input), AudioError> {
    let context = Context::new(memory, producer)?;
    let mut midi = midir::MidiInput::new("Acacia MIDI input").map_err(error)?;
    midi.ignore(midir::Ignore::None);
    let port = midi
        .find_port_by_id(id)
        .ok_or_else(|| AudioError::DeviceLost(format!("MIDI input {id}")))?;
    let info = MidiPortInfo {
        id: port.id(),
        name: midi.port_name(&port).map_err(error)?,
        direction: MidiDirection::Input,
    };
    let connection = midi
        .connect(
            &port,
            "Acacia MIDI input",
            |timestamp, bytes, context| context.producer.push(timestamp, bytes),
            context,
        )
        .map_err(error)?;
    Ok((info, Input(Some(connection))))
}

struct NativeOutput {
    connection: Option<midir::MidiOutputConnection>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Output for NativeOutput {
    fn send(&mut self, bytes: &[u8]) -> Result<(), AudioError> {
        self.connection
            .as_mut()
            .expect("open output connection")
            .send(bytes)
            .map_err(error)
    }
}

impl Drop for NativeOutput {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
    }
}

pub(crate) fn open_output(
    memory: &AudioMemory,
    id: &str,
) -> Result<(MidiPortInfo, OutputSink), AudioError> {
    let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<NativeOutput>() as u64)?;
    let midi = midir::MidiOutput::new("Acacia MIDI output").map_err(error)?;
    let port = midi
        .find_port_by_id(id)
        .ok_or_else(|| AudioError::DeviceLost(format!("MIDI output {id}")))?;
    let info = MidiPortInfo {
        id: port.id(),
        name: midi.port_name(&port).map_err(error)?,
        direction: MidiDirection::Output,
    };
    let connection = midi.connect(&port, "Acacia MIDI output").map_err(error)?;
    Ok((
        info,
        Box::new(NativeOutput {
            connection: Some(connection),
            _storage: storage,
        }),
    ))
}
