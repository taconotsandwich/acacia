use crate::MidiHost;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::deadline::DeadlineUpdate;
use acacia_audio_clock::ports::{DeadlineSink, ScheduleHost};
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use crossbeam_channel::{Receiver, Sender};
use std::sync::Arc;

/// The audio runtime MIDI tests schedule against: a clock at the default
/// output rate, a memory budget, and optionally a runtime generation.
pub(crate) struct TestHost {
    clock: Arc<DspClock>,
    deadlines: Arc<Deadlines>,
    runtime: Option<(AudioRuntimeControl, u64)>,
}

struct Deadlines {
    memory: AudioMemory,
    sender: Sender<DeadlineUpdate>,
}

impl DeadlineSink for Deadlines {
    fn memory(&self) -> &AudioMemory {
        &self.memory
    }

    fn publish_deadline_update(&self, update: DeadlineUpdate) -> Result<(), AudioError> {
        self.sender
            .try_send(update)
            .map_err(|_| AudioError::CommandQueueFull)
    }
}

impl TestHost {
    /// A host without a runtime; the receiver gets every published tempo
    /// update.
    pub(crate) fn new() -> (Self, Receiver<DeadlineUpdate>) {
        Self::build(AudioMemory::default(), None)
    }

    /// A host on a freshly begun generation of `control`.
    pub(crate) fn on_runtime(control: &AudioRuntimeControl) -> Self {
        let generation = control.begin_generation();
        Self::build(control.memory.clone(), Some((control.clone(), generation))).0
    }

    fn build(
        memory: AudioMemory,
        runtime: Option<(AudioRuntimeControl, u64)>,
    ) -> (Self, Receiver<DeadlineUpdate>) {
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let host = Self {
            clock: Arc::new(DspClock::new(48_000)),
            deadlines: Arc::new(Deadlines { memory, sender }),
            runtime,
        };
        (host, receiver)
    }

    pub(crate) fn memory(&self) -> AudioMemory {
        self.deadlines.memory.clone()
    }

    pub(crate) fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }

    /// Retires the host's runtime generation, as `AudioState` does.
    pub(crate) fn request_stop_all(&self) -> bool {
        let Some((control, generation)) = &self.runtime else {
            return false;
        };
        control.retire(*generation);
        control.current_generation() != *generation
    }
}

impl ScheduleHost for TestHost {
    fn clock_handle(&self) -> Arc<DspClock> {
        TestHost::clock_handle(self)
    }

    fn deadline_sink(&self) -> Arc<dyn DeadlineSink> {
        Arc::<Deadlines>::clone(&self.deadlines)
    }

    fn schedule_generation(&self) -> u64 {
        self.runtime
            .as_ref()
            .map_or(0, |(_, generation)| *generation)
    }
}

impl MidiHost for TestHost {
    fn memory(&self) -> AudioMemory {
        TestHost::memory(self)
    }

    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        self.runtime.clone()
    }
}
