use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use acacia_audio_clock::DspClock;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

#[derive(Clone)]
pub struct CommandSink {
    pub sender: AudioCommandSender,
    pub diagnostics: AudioDiagnostics,
    pub runtime: Option<RuntimeCommandControl>,
    pub generation: u64,
    pub clock: Arc<DspClock>,
    pub memory: acacia_audio_core::AudioMemory,
    pub capture: Arc<dyn acacia_audio_capture_api::CommandRecorder<AudioCommand>>,
}

impl CommandSink {
    pub fn memory(&self) -> &acacia_audio_core::AudioMemory {
        &self.memory
    }

    pub fn send(&self, command: AudioCommand) -> Result<(), acacia_audio_core::AudioError> {
        self.try_send(command)
            .map_err(|_| acacia_audio_core::AudioError::CommandQueueFull)
    }

    #[allow(clippy::result_large_err)]
    pub fn try_send(&self, command: AudioCommand) -> Result<(), AudioCommand> {
        send_command(
            &self.sender,
            &self.diagnostics,
            self.runtime
                .as_ref()
                .map(|control| control.generation.as_ref()),
            self.generation,
            &self.clock,
            self.capture.as_ref(),
            command,
        )
    }
}

impl acacia_audio_clock::ports::DeadlineSink for CommandSink {
    fn memory(&self) -> &acacia_audio_core::AudioMemory {
        self.memory()
    }

    fn publish_deadline_update(
        &self,
        update: acacia_audio_clock::clock::deadline::DeadlineUpdate,
    ) -> Result<(), acacia_audio_core::AudioError> {
        self.send(AudioCommand::UpdateMusicalDeadlines(update))
    }
}

#[allow(clippy::result_large_err)]
pub fn send_command(
    sender: &AudioCommandSender,
    diagnostics: &AudioDiagnostics,
    runtime: Option<&AtomicU64>,
    generation: u64,
    clock: &DspClock,
    capture: &dyn acacia_audio_capture_api::CommandRecorder<AudioCommand>,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    let result = capture.submit(command, clock.current_samples(), &mut |command| {
        send_uncaptured(sender, runtime, generation, command)
    });
    if result.is_err() {
        diagnostics.drop_command();
    }
    result
}

#[allow(clippy::result_large_err)]
pub fn send_uncaptured(
    sender: &AudioCommandSender,
    runtime: Option<&AtomicU64>,
    generation: u64,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    match sender {
        AudioCommandSender::Direct(sender) => {
            sender.try_send(command).map_err(|error| error.into_inner())
        }
        AudioCommandSender::Runtime(sender) => {
            if runtime.is_some_and(|control| control.load(Ordering::Acquire) != generation) {
                return Err(command);
            }
            sender
                .try_send(RuntimeAudioCommand {
                    generation,
                    command,
                })
                .map_err(|error| error.command)
        }
    }
}

#[derive(Clone)]
pub struct RuntimeCommandControl {
    pub generation: Arc<AtomicU64>,
    pub keepalive:
        Arc<dyn std::any::Any + Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe>,
}
