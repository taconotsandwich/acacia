use super::*;

impl AudioState {
    pub fn capture_commands(
        &self,
        options: acacia_audio_mixer::command_capture::AudioCommandCaptureOptions,
    ) -> Result<crate::AudioCommandCapture, acacia_audio_core::AudioError> {
        self.command_capture
            .start(
                options,
                &self.runtime_config,
                &self.memory(),
                self.clock.current_samples(),
                self.runtime_generation,
                |command| {
                    super::command_sink::send_uncaptured(
                        &self.command_tx,
                        self.runtime_control.as_ref(),
                        self.runtime_generation,
                        command,
                    )
                    .map_err(|_| acacia_audio_core::AudioError::CommandQueueFull)
                },
            )
            .map(|inner| crate::command_capture::AudioCommandCapture { inner })
    }
}
