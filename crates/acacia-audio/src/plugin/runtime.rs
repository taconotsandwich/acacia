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
        let mixer = self.engine.get_mut().expect("disabled audio engine lock");
        let command_rx = self
            .command_rx
            .get_mut()
            .expect("disabled audio receiver lock");
        let control = &self.runtime_control;
        let generation = &mut self.active_generation;
        synchronize_no_output_generation(control, generation, mixer);
        while let Ok(queued) = command_rx.pop() {
            synchronize_no_output_generation(control, generation, mixer);
            mixer.drain_reclaims();
            if queued.generation == *generation {
                mixer
                    .apply_command(queued.command)
                    .expect("game thread drains reclaims before commands");
            } else {
                mixer
                    .reclaim_command(queued.command)
                    .expect("game thread drains reclaims before retiring commands");
            }
        }
        synchronize_no_output_generation(control, generation, mixer);
        mixer.drain_reclaims();
    }

    /// Mix `frames` as the device would ask for them, after applying the
    /// commands queued so far, and move the DSP clock past them. The samples
    /// come back interleaved at the output's channel count and the config's
    /// sample rate. A paused clock renders silence and stands still.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        self.drain();
        let engine = self.engine.get_mut().expect("disabled audio engine lock");
        let channels = engine.render_limits().out_channels;
        let clock = engine.clock_handle();
        let mut output = vec![0.0; frames * channels];
        if frames > 0 && !clock.is_paused() {
            engine.render(&mut output, frames, channels, clock.sample_rate());
            clock.advance_rendered(frames as u64);
        }
        output
    }
}

fn synchronize_no_output_generation(
    control: &AudioRuntimeControl,
    generation: &mut u64,
    mixer: &mut MixerEngine,
) {
    let requested = control.current_generation();
    if requested != *generation {
        mixer.reset_runtime_generation();
        *generation = requested;
    }
}

#[cfg(test)]
#[path = "../tests/plugin/offline.rs"]
mod tests;
