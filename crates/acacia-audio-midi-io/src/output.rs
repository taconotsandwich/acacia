#[cfg(feature = "script-bridge")]
use super::MidiSchedulerInternal as _;
use super::{MidiPortInfo, MidiQueueStatus, MidiScheduleId, MidiScheduler};
use crate::MidiHost;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_midi::{MidiQueueOptions, message::MidiMessage};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Condvar;
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(feature = "test-support")]
pub mod failure;

#[cfg(not(feature = "test-support"))]
pub(super) mod failure;

#[cfg(not(target_arch = "wasm32"))]
#[cfg(feature = "test-support")]
pub mod native;

#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(feature = "test-support"))]
mod native;

#[cfg(feature = "test-support")]
pub mod pump;

#[cfg(not(feature = "test-support"))]
mod pump;
#[cfg(not(target_arch = "wasm32"))]
use native::Worker;

#[cfg(target_arch = "wasm32")]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(target_arch = "wasm32")]
#[cfg(not(feature = "test-support"))]
mod web;
#[cfg(target_arch = "wasm32")]
use web::Worker;

#[derive(Debug, Clone)]
pub struct MidiOutputStatus {
    pub queue: MidiQueueStatus,
    pub sent: u64,
    pub failed: u64,
    pub closed: bool,
    pub connected: bool,
    pub last_error: Option<String>,
}

struct State {
    scheduler: MidiScheduler,
    sent: u64,
    failed: u64,
    stopping: bool,
    closed: bool,
    connected: bool,
    last_error: Option<failure::Failure>,
}
struct Shared {
    state: Mutex<State>,
    #[cfg(not(target_arch = "wasm32"))]
    wake: Condvar,
    storage: acacia_audio_core::memory::MemoryReservation,
}

impl Shared {
    fn notify(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.wake.notify_one();
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Owns a device connection and one output worker. Scheduling and cancellation
/// run on control threads; backend sends never run inside an audio callback.
pub struct MidiOutput {
    port: MidiPortInfo,
    runtime: super::runtime::Runtime,
    shared: Arc<Shared>,
    worker: Option<Worker>,
    _port_storage: acacia_audio_core::memory::MemoryReservation,
}

impl MidiOutput {
    pub fn open(
        audio: &impl MidiHost,
        port_id: &str,
        options: MidiQueueOptions,
    ) -> Result<Self, AudioError> {
        Self::connect(audio, options, || {
            super::backend::open_output(&audio.memory(), port_id)
        })
    }

    fn connect(
        audio: &impl MidiHost,
        options: MidiQueueOptions,
        open: impl FnOnce() -> Result<(MidiPortInfo, super::backend::OutputSink), AudioError>,
    ) -> Result<Self, AudioError> {
        options.validate()?;
        let runtime = super::runtime::Runtime::new(audio)?;
        let memory = audio.memory();
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Shared>() as u64,
        )?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                scheduler: MidiScheduler::new(audio, options)?,
                sent: 0,
                failed: 0,
                stopping: false,
                closed: false,
                connected: false,
                last_error: None,
            }),
            #[cfg(not(target_arch = "wasm32"))]
            wake: Condvar::new(),
            storage,
        });
        let (port, sink) = open()?;
        let port_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            (port.id.capacity() as u64)
                .checked_add(port.name.capacity() as u64)
                .ok_or_else(|| super::invalid("MIDI port text capacity overflow"))?,
        )?;
        let worker = Worker::new(Arc::clone(&shared), sink)?;
        Ok(Self {
            port,
            runtime,
            shared,
            worker: Some(worker),
            _port_storage: port_storage,
        })
    }

    pub fn port(&self) -> &MidiPortInfo {
        &self.port
    }

    pub fn schedule(
        &self,
        at: impl Into<ScheduledTime>,
        message: MidiMessage,
    ) -> Result<MidiScheduleId, AudioError> {
        self.with_scheduler(|scheduler| scheduler.schedule(at, message))
    }

    fn with_scheduler(
        &self,
        enqueue: impl FnOnce(&mut MidiScheduler) -> Result<MidiScheduleId, AudioError>,
    ) -> Result<MidiScheduleId, AudioError> {
        let mut state = self.shared.lock();
        if state.stopping {
            return Err(super::invalid("MIDI output is closed"));
        }
        let id = enqueue(&mut state.scheduler)?;
        self.shared.notify();
        Ok(id)
    }

    /// Queue for the currently observed DSP sample. Clock/session pause holds
    /// this message just like a scheduled message.
    pub fn send(&self, message: MidiMessage) -> Result<MidiScheduleId, AudioError> {
        self.schedule(self.runtime.clock.current_samples(), message)
    }

    /// True guarantees that the message was still queued and will not be sent.
    pub fn cancel(&self, id: MidiScheduleId) -> bool {
        self.shared.lock().scheduler.cancel(id)
    }

    pub fn clear(&self) -> usize {
        self.shared.lock().scheduler.clear()
    }

    pub fn status(&self) -> MidiOutputStatus {
        let state = self.shared.lock();
        MidiOutputStatus {
            queue: state.scheduler.status(),
            sent: state.sent,
            failed: state.failed,
            closed: state.closed,
            connected: state.connected && !state.stopping,
            last_error: state
                .last_error
                .as_ref()
                .map(|error| error.as_str().to_owned()),
        }
    }

    /// Discard queued messages, wait for an in-flight send, then close the port.
    pub fn close(&mut self) {
        {
            let mut state = self.shared.lock();
            state.stopping = true;
            state.scheduler.clear();
            self.shared.notify();
        }
        if let Some(worker) = self.worker.take()
            && let Err(error) = worker.close()
        {
            let mut state = self.shared.lock();
            state.closed = true;
            state.last_error = Some(failure::Failure::new(&error, &self.shared.storage));
        }
    }
}

#[cfg(feature = "script-bridge")]
pub trait MidiOutputInternal: Sized {
    fn schedule_bytes(&self, at: ScheduledTime, bytes: &[u8])
    -> Result<MidiScheduleId, AudioError>;
    fn send_bytes(&self, bytes: &[u8]) -> Result<MidiScheduleId, AudioError>;
}

#[cfg(feature = "script-bridge")]
impl MidiOutputInternal for MidiOutput {
    fn schedule_bytes(
        &self,
        at: ScheduledTime,
        bytes: &[u8],
    ) -> Result<MidiScheduleId, AudioError> {
        self.with_scheduler(|scheduler| scheduler.schedule_bytes(at, bytes))
    }

    fn send_bytes(&self, bytes: &[u8]) -> Result<MidiScheduleId, AudioError> {
        self.schedule_bytes(self.runtime.clock.current_samples().into(), bytes)
    }
}

impl Drop for MidiOutput {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/midi/output.rs"]
#[cfg(feature = "test-support")]
pub mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/midi/output.rs"]
#[cfg(not(feature = "test-support"))]
mod tests;
