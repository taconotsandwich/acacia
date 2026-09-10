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
    let Some(mut sink) = sink else {
        return;
    };
    let AudioNoOutputSink {
        engine,
        command_rx,
        runtime_control,
        active_generation,
    } = &mut *sink;
    let mixer = engine.get_mut().expect("disabled audio engine lock");
    let command_rx = command_rx.get_mut().expect("disabled audio receiver lock");
    synchronize_no_output_generation(runtime_control, active_generation, mixer);
    while let Ok(queued) = command_rx.pop() {
        synchronize_no_output_generation(runtime_control, active_generation, mixer);
        mixer.drain_reclaims();
        if queued.generation == *active_generation {
            mixer
                .apply_command(queued.command)
                .expect("game thread drains reclaims before commands");
        } else {
            mixer
                .reclaim_command(queued.command)
                .expect("game thread drains reclaims before retiring commands");
        }
    }
    synchronize_no_output_generation(runtime_control, active_generation, mixer);
    mixer.drain_reclaims();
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
