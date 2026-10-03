use super::*;

pub(super) fn drain_audio_reclaims(state: Option<acacia_ecs::ResMut<'_, AudioState>>) {
    if let Some(mut state) = state {
        state.drain_reclaims();
        state.reconcile_voices();
    }
}

pub(super) fn drain_no_output_audio_commands(
    sink: Option<acacia_ecs::ResMut<'_, AudioNoOutputSink>>,
) {
    if let Some(mut sink) = sink {
        sink.drain();
    }
}

impl AudioNoOutputSink {
    /// Apply every command queued so far to the engine.
    fn drain(&mut self) {
        self.renderer
            .get_mut()
            .expect("manual audio renderer lock")
            .drain();
    }

    /// Mix `frames` as the device would ask for them, after applying the
    /// commands queued so far, and move the DSP clock past them. The samples
    /// come back interleaved at the output's channel count and the config's
    /// sample rate. A paused clock renders silence and stands still.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let renderer = self.renderer.get_mut().expect("manual audio renderer lock");
        let channels = renderer.channels();
        let mut output = vec![0.0; frames * channels];
        renderer.render_into(&mut output);
        output
    }
}

#[cfg(test)]
#[path = "../tests/plugin/offline.rs"]
mod tests;
