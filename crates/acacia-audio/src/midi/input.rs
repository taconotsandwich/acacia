use super::{MidiDecoderStatus, MidiMessage, MidiPortInfo, runtime::Runtime};
use crate::{AudioError, AudioState};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

mod queue;
pub(super) use queue::Producer;

#[derive(Debug, Clone, Copy)]
pub struct MidiInputOptions {
    pub capacity: u32,
    pub max_message_bytes: u32,
}

impl Default for MidiInputOptions {
    fn default() -> Self {
        Self {
            capacity: 256,
            max_message_bytes: 4096,
        }
    }
}

impl MidiInputOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        if !(1..=65536).contains(&self.capacity)
            || !(3..=super::MAX_MIDI_MESSAGE_BYTES as u32).contains(&self.max_message_bytes)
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
pub struct MidiInputEventInfo {
    pub timestamp_micros: u64,
    /// DSP clock observed when the complete message arrived, at render-block
    /// resolution. The backend timestamp above has a backend-specific epoch.
    pub dsp_sample: u64,
    pub byte_count: u32,
    pub clock_paused: bool,
}

#[derive(Debug)]
pub struct MidiInputEvent {
    pub info: MidiInputEventInfo,
    pub message: MidiMessage,
}

#[derive(Debug, Clone)]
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
    _storage: crate::memory::MemoryReservation,
}

pub struct MidiInput {
    port: MidiPortInfo,
    connection: Option<super::backend::Input>,
    reader: queue::Reader,
    last_error: Option<String>,
}

impl MidiInput {
    pub fn open(
        audio: &AudioState,
        port_id: &str,
        options: MidiInputOptions,
    ) -> Result<Self, AudioError> {
        let (producer, reader) = queue::channel(audio, options)?;
        let (port, connection) = super::backend::open_input(port_id, producer)?;
        Ok(Self {
            port,
            connection: Some(connection),
            reader,
            last_error: None,
        })
    }

    pub fn port(&self) -> &MidiPortInfo {
        &self.port
    }

    pub fn status(&self) -> MidiInputStatus {
        let mut status = self.reader.status();
        let ready = self
            .connection
            .as_ref()
            .map(|connection| connection.ready());
        status.connected = matches!(ready, Some(Ok(true))) && !status.closed;
        status.last_error = match ready {
            Some(Err(error)) => Some(error.to_string()),
            _ => self.last_error.clone(),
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
                self.last_error = Some(error.to_string());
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
