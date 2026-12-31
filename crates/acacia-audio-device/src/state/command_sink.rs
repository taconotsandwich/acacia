use super::*;
use acacia_audio_mixer::{state::AudioCommandSender, state::command_sink::CommandSink};

impl AudioState {
    pub(crate) fn command_sink(&self) -> CommandSink {
        build_sink(
            &self.command_tx,
            &self.diagnostics,
            self.runtime_control.as_ref(),
            self.runtime_generation,
            &self.clock,
            self.memory(),
            &self.command_capture,
        )
    }

    pub(crate) fn render_resources(&self) -> Option<acacia_audio_mixer::mixer::control::RenderResources> {
        self.runtime_control
            .as_ref()
            .and_then(AudioRuntimeControl::render_resources)
    }
}
impl acacia_audio_clock::ports::ScheduleHost for AudioState {
    fn clock_handle(&self) -> Arc<DspClock> {
        self.clock_handle()
    }
    fn deadline_sink(&self) -> Arc<dyn acacia_audio_clock::ports::DeadlineSink> {
        Arc::<CommandSink>::clone(&self.deadline_sink)
    }
    fn schedule_generation(&self) -> u64 {
        self.runtime_generation
    }
}
impl acacia_audio_midi_io::MidiHost for AudioState {
    fn memory(&self) -> acacia_audio_core::AudioMemory {
        AudioState::memory(self)
    }
    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        AudioState::runtime_lifecycle(self)
    }
}

// Scripts hold `Audio`, and make MIDI ports, schedulers and playback on it.
impl acacia_audio_clock::ports::ScheduleHost for Audio {
    fn clock_handle(&self) -> Arc<DspClock> {
        self.state.clock_handle()
    }
    fn deadline_sink(&self) -> Arc<dyn acacia_audio_clock::ports::DeadlineSink> {
        acacia_audio_clock::ports::ScheduleHost::deadline_sink(&self.state)
    }
    fn schedule_generation(&self) -> u64 {
        self.state.runtime_generation
    }
}
impl acacia_audio_midi_io::MidiHost for Audio {
    fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.state.memory()
    }
    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        self.state.runtime_lifecycle()
    }
}

pub(super) fn build_sink(
    sender: &AudioCommandSender,
    diagnostics: &AudioDiagnostics,
    runtime: Option<&AudioRuntimeControl>,
    generation: u64,
    clock: &Arc<DspClock>,
    memory: acacia_audio_core::AudioMemory,
    capture: &Arc<acacia_audio_capture::CaptureSlot>,
) -> CommandSink {
    CommandSink {
        sender: sender.clone(),
        diagnostics: diagnostics.clone(),
        runtime: runtime.map(
            |control| acacia_audio_mixer::state::command_sink::RuntimeCommandControl {
                generation: Arc::clone(&control.generation),
                keepalive: control.0.clone(),
            },
        ),
        generation,
        clock: Arc::clone(clock),
        memory,
        capture: Arc::<acacia_audio_capture::CaptureSlot>::clone(capture),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn send_command(
    sender: &AudioCommandSender,
    diagnostics: &AudioDiagnostics,
    runtime: Option<&AudioRuntimeControl>,
    generation: u64,
    clock: &DspClock,
    capture: &acacia_audio_capture::CaptureSlot,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    acacia_audio_mixer::state::command_sink::send_command(
        sender,
        diagnostics,
        runtime.map(|control| control.generation.as_ref()),
        generation,
        clock,
        capture,
        command,
    )
}
#[allow(clippy::result_large_err)]
pub(super) fn send_uncaptured(
    sender: &AudioCommandSender,
    runtime: Option<&AudioRuntimeControl>,
    generation: u64,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    acacia_audio_mixer::state::command_sink::send_uncaptured(
        sender,
        runtime.map(|control| control.generation.as_ref()),
        generation,
        command,
    )
}
