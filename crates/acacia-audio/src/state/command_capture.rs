use super::*;

impl AudioState {
    pub fn capture_commands(
        &self,
        options: crate::AudioCommandCaptureOptions,
    ) -> Result<crate::AudioCommandCapture, crate::AudioError> {
        self.command_capture.start(
            options,
            self.clock.sample_rate(),
            self.clock.current_samples(),
            self.runtime_generation,
        )
    }
}
