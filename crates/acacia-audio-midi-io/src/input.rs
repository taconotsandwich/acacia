use super::{MidiPortInfo, runtime::Runtime};
use crate::MidiHost;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_midi::{decoder::MidiDecoderStatus, message::MidiMessage};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[cfg(feature = "test-support")]
pub mod queue;

#[cfg(not(feature = "test-support"))]
mod queue;
pub(super) use queue::Producer;

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct MidiInputOptions {
    pub capacity: u32,
    pub max_message_bytes: u32,
}

impl MidiInputOptions {
    /// Replaces [`Self::capacity`].
    pub fn with_capacity(mut self, capacity: u32) -> Self {
        self.capacity = capacity;
        self
    }

    /// Replaces [`Self::max_message_bytes`].
    pub fn with_max_message_bytes(mut self, max_message_bytes: u32) -> Self {
        self.max_message_bytes = max_message_bytes;
        self
    }
}

impl Default for MidiInputOptions {
    fn default() -> Self {
        Self {
            capacity: 256,
            max_message_bytes: 4096,
        }
    }
}

impl Validate for MidiInputOptions {
    fn validate(&self) -> Result<(), AudioError> {
        if !(1..=65536).contains(&self.capacity)
            || !(3..=acacia_audio_midi::message::MidiMessage::MAX_BYTES as u32).contains(&self.max_message_bytes)
            || u64::from(self.capacity) * u64::from(self.max_message_bytes) > 67_108_864
        {
            return Err(super::invalid(
                "input requires 1..=65536 slots, 3..=1048576 bytes per message, and at most 64 MiB of slot storage",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiInputEventInfo {
    pub timestamp_micros: u64,
    /// DSP clock observed when the complete message arrived, at render-block
    /// resolution. The backend timestamp above has a backend-specific epoch.
    pub dsp_sample: u64,
    pub byte_count: u32,
    pub clock_paused: bool,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct MidiInputEvent {
    pub info: MidiInputEventInfo,
    pub message: MidiMessage,
}

#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MidiInputStatus {
    pub decoder: MidiDecoderStatus,
    pub dropped: u64,
    pub buffered: u32,
    pub buffered_bytes: u64,
    pub closed: bool,
    pub runtime_active: bool,
    pub connected: bool,
    pub last_error: Option<String>,
}
struct Shared {
    messages: AtomicU64,
    malformed: AtomicU64,
    oversized: AtomicU64,
    partial_bytes: AtomicU64,
    dropped: AtomicU64,
    buffered_bytes: AtomicU64,
    closed: AtomicBool,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

pub struct MidiInput {
    port: MidiPortInfo,
    connection: Option<super::backend::Input>,
    reader: queue::Reader,
    last_error: Option<super::output::failure::Failure>,
    port_storage: acacia_audio_core::memory::MemoryReservation,
}

impl MidiInput {
    pub fn open(audio: &impl MidiHost, port_id: &str, options: MidiInputOptions) -> Result<Self, AudioError> {
        let (producer, reader) = queue::channel(audio, options)?;
        let (port, connection) = super::backend::open_input(&audio.memory(), port_id, producer)?;
        let port_storage = audio.memory().reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            (port.id.capacity() as u64)
                .checked_add(port.name.capacity() as u64)
                .ok_or_else(|| super::invalid("MIDI port text capacity overflow"))?,
        )?;
        Ok(Self {
            port,
            connection: Some(connection),
            reader,
            last_error: None,
            port_storage,
        })
    }

    pub fn port(&self) -> &MidiPortInfo {
        &self.port
    }

    pub fn status(&self) -> MidiInputStatus {
        let mut status = self.reader.status();
        let ready = self.connection.as_ref().map(|connection| connection.ready());
        status.connected = matches!(ready, Some(Ok(true))) && !status.closed;
        status.last_error = match ready {
            Some(Err(error)) => Some(error.to_string()),
            _ => self.last_error.as_ref().map(|error| error.as_str().to_owned()),
        };
        status.closed |= status.last_error.is_some();
        status
    }

    /// Byte count of the next complete message, without consuming it.
    pub fn next_message_bytes(&mut self) -> usize {
        self.reader.next_message_bytes()
    }

    /// A short destination is rejected without consuming or writing any bytes.
    pub fn read(&mut self, output: &mut [u8]) -> Result<Option<MidiInputEventInfo>, AudioError> {
        self.reader.read(output)
    }

    pub fn poll(&mut self) -> Option<MidiInputEvent> {
        self.reader.poll()
    }

    /// Stop callbacks; already buffered messages remain readable.
    pub fn close(&mut self) {
        if let Some(connection) = self.connection.take() {
            if let Err(error) = connection.ready() {
                self.last_error = Some(super::output::failure::Failure::new(&error, &self.port_storage));
            }
            connection.close();
        }
        self.reader.shared.closed.store(true, Ordering::Release);
    }
}

impl Drop for MidiInput {
    fn drop(&mut self) {
        self.close();
    }
}
