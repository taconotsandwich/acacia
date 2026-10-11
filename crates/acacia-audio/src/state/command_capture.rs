use super::*;

impl AudioState {
    pub fn capture_commands(
        &self,
        options: crate::AudioCommandCaptureOptions,
    ) -> Result<crate::AudioCommandCapture, crate::AudioError> {
        self.command_capture.start(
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
                .map_err(|_| crate::AudioError::CommandQueueFull)
            },
        )
    }
}
