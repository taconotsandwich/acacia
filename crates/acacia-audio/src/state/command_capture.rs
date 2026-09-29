use super::*;

impl AudioState {
    pub fn capture_commands(
        &self,
        options: crate::AudioCommandCaptureOptions,
    ) -> Result<crate::AudioCommandCapture, crate::AudioError> {
        self.command_capture.start(
            options,
            &self.runtime_config,
            self.clock.current_samples(),
            self.runtime_generation,
        )
    }
}
