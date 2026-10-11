use super::*;

#[derive(Clone)]
pub(crate) struct CommandSink {
    pub(super) sender: AudioCommandSender,
    pub(super) diagnostics: AudioDiagnostics,
    pub(super) runtime: Option<AudioRuntimeControl>,
    pub(super) generation: u64,
    pub(super) clock: Arc<DspClock>,
    memory: crate::AudioMemory,
    pub(super) capture: Arc<crate::command_capture::CaptureSlot>,
}

impl CommandSink {
    pub(crate) fn memory(&self) -> &crate::AudioMemory {
        &self.memory
    }

    pub fn send(&self, command: AudioCommand) -> Result<(), crate::AudioError> {
        self.try_send(command)
            .map_err(|_| crate::AudioError::CommandQueueFull)
    }

    #[allow(clippy::result_large_err)]
    pub fn try_send(&self, command: AudioCommand) -> Result<(), AudioCommand> {
        send_command(
            &self.sender,
            &self.diagnostics,
            self.runtime.as_ref(),
            self.generation,
            &self.clock,
            &self.capture,
            command,
        )
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn send_command(
    sender: &AudioCommandSender,
    diagnostics: &AudioDiagnostics,
    runtime: Option<&AudioRuntimeControl>,
    generation: u64,
    clock: &DspClock,
    capture: &crate::command_capture::CaptureSlot,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    let result = capture.submit(command, clock.current_samples(), |command| {
        send_uncaptured(sender, runtime, generation, command)
    });
    if result.is_err() {
        diagnostics.drop_command();
    }
    result
}

#[allow(clippy::result_large_err)]
pub(super) fn send_uncaptured(
    sender: &AudioCommandSender,
    runtime: Option<&AudioRuntimeControl>,
    generation: u64,
    command: AudioCommand,
) -> Result<(), AudioCommand> {
    match sender {
        AudioCommandSender::Direct(sender) => {
            sender.try_send(command).map_err(|error| error.into_inner())
        }
        AudioCommandSender::Runtime(sender) => {
            if runtime.is_some_and(|control| control.current_generation() != generation) {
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

impl AudioState {
    pub(crate) fn schedule_generation(&self) -> u64 {
        self.runtime_generation
    }

    pub(crate) fn command_sink(&self) -> CommandSink {
        CommandSink {
            sender: self.command_tx.clone(),
            diagnostics: self.diagnostics.clone(),
            runtime: self.runtime_control.clone(),
            generation: self.runtime_generation,
            clock: Arc::clone(&self.clock),
            memory: self.memory(),
            capture: Arc::clone(&self.command_capture),
        }
    }

    pub(crate) fn render_resources(&self) -> Option<crate::mixer::control::RenderResources> {
        self.runtime_control
            .as_ref()
            .and_then(AudioRuntimeControl::render_resources)
    }
}
