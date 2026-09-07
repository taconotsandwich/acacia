use super::*;

pub(super) fn drain_retired_runtime_commands(
    receiver: &crossbeam_channel::Receiver<RuntimeAudioCommand>,
) -> usize {
    let mut drained = 0;
    while let Ok(command) = receiver.try_recv() {
        command
            .command
            .report_retired(crate::PlaybackState::Stopped, 0);
        drop(command);
        drained += 1;
    }
    drained
}

pub(super) fn start_process_audio_reclaim_drainer() -> Result<(), String> {
    let receiver = PROCESS_AUDIO_RECLAIM_RX
        .lock()
        .map_err(|_| "process audio reclaim receiver lock poisoned".to_string())?
        .clone();
    let Some(receiver) = receiver else {
        return Ok(());
    };
    if PROCESS_AUDIO_RECLAIM_DRAINER_STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok(());
    }

    if let Err(error) = spawn_process_audio_reclaim_drainer(receiver) {
        PROCESS_AUDIO_RECLAIM_DRAINER_STARTED.store(false, Ordering::Release);
        return Err(error);
    }
    Ok(())
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn spawn_process_audio_reclaim_drainer(
    receiver: crossbeam_channel::Receiver<Reclaim>,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("acacia-audio-reclaim".to_string())
        .spawn(move || drain_reclaims_until_disconnected(receiver))
        .map_err(|error| format!("failed to spawn reclaim thread: {error}"))?;
    Ok(())
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn spawn_process_audio_reclaim_drainer(
    receiver: crossbeam_channel::Receiver<Reclaim>,
) -> Result<(), String> {
    use wasm_bindgen::{closure::Closure, JsCast};

    let window = web_sys::window()
        .ok_or_else(|| "browser window is unavailable for reclaim draining".to_string())?;
    let drain = Closure::wrap(Box::new(move || {
        drain_reclaims(&receiver);
    }) as Box<dyn FnMut()>);
    window
        .set_interval_with_callback_and_timeout_and_arguments_0(drain.as_ref().unchecked_ref(), 16)
        .map_err(|_| "failed to schedule browser reclaim draining".to_string())?;
    drain.forget();
    Ok(())
}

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
    synchronize_no_output_generation(runtime_control, active_generation, mixer);
    while let Ok(queued) = command_rx.try_recv() {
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
