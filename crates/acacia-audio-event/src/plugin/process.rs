use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_device::mixer::control::AudioMixerInternal as _;
use acacia_audio_mixer::config::output::AudioConfigOutputInternal;

static PROCESS_AUDIO_RUNTIME: Mutex<Option<ProcessRuntime>> = Mutex::new(None);

struct ProcessRuntime {
    handles: AudioRuntimeHandles,
    output: OutputLifetime,
    #[cfg(not(target_arch = "wasm32"))]
    recovery: super::recovery::Recovery,
}

pub(super) fn process_lifetime_audio_runtime(
    config: &AudioConfig,
    memory: Option<acacia_audio_core::AudioMemory>,
) -> AudioRuntimeHandles {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    prepare_process_runtime(config, memory, &mut process)
}

fn prepare_process_runtime(
    config: &AudioConfig,
    memory: Option<acacia_audio_core::AudioMemory>,
    process: &mut Option<ProcessRuntime>,
) -> AudioRuntimeHandles {
    // Promotion of an existing application retains its bank and allocation
    // owner. A process runtime belonging to another owner must be retired
    // before installing it, just as its old command generation is retired.
    if process.as_ref().is_some_and(|runtime| {
        memory
            .as_ref()
            .is_some_and(|memory| !memory.is_same(&runtime.handles.runtime_control.memory))
    }) {
        let previous = process.take().expect("existing process runtime");
        let control = previous.handles.runtime_control.clone();
        control.retire(previous.handles.generation);
        close_runtime(&control, previous);
    }
    if let Some(runtime) = process.as_mut() {
        #[cfg(target_arch = "wasm32")]
        update_selection(runtime);
        let runtime = &mut runtime.handles;
        let resources = runtime
            .runtime_control
            .render_resources()
            .expect("installed audio resources");
        let effective = &runtime.effective_config;
        let graph =
            match AudioMixer::reset_graph(effective, &resources, &runtime.runtime_control.memory) {
                Ok(graph) => graph,
                Err(error) => {
                    let control = AudioRuntimeControl::new(runtime.runtime_control.memory.clone());
                    let generation = control.begin_generation();
                    return failed_output_handles(
                        effective,
                        control,
                        generation,
                        AudioDiagnostics::default(),
                        error.to_string(),
                    );
                }
            };
        let (command_tx, command_rx) = runtime_channel(effective.command_queue_capacity);
        runtime.generation = runtime.runtime_control.begin_generation();
        runtime
            .runtime_control
            .updates
            .publish(runtime.generation, command_rx, graph);
        runtime.command_tx = command_tx;
        return runtime.clone();
    }

    let runtime_control = AudioRuntimeControl::new(memory.unwrap_or_default());
    #[cfg(not(target_arch = "wasm32"))]
    runtime_control
        .output_selection_supported
        .store(true, std::sync::atomic::Ordering::Release);
    let generation = runtime_control.begin_generation();
    let diagnostics = AudioDiagnostics::default();
    let mut effective_config = config.clone();
    let mut output_error = None;
    let opened = match config.select_output(|selected| {
        open_process_output(selected, &diagnostics, &runtime_control, None)
    }) {
        Ok((output, selected, error)) => {
            effective_config = selected;
            output_error = error;
            Ok(output)
        }
        Err(error) => Err(error),
    };
    match opened {
        Ok((stream, resources)) => {
            #[cfg(target_arch = "wasm32")]
            {
                effective_config.output_device = None;
            }
            effective_config.sample_rate = resources.clock.sample_rate();
            if let Some(format) = &resources.format {
                effective_config.output_backend = Some(format.backend);
            }
            let runtime = AudioRuntimeHandles {
                command_tx: resources.commands,
                clock: resources.clock,
                diagnostics,
                reclaim_rx: resources.reclaims,
                runtime_control,
                generation,
                effective_config,
                output: resources.format,
                output_error,
            };
            *process = Some(ProcessRuntime {
                handles: runtime.clone(),
                output: stream,
                #[cfg(not(target_arch = "wasm32"))]
                recovery: Default::default(),
            });
            runtime
        }
        Err(err) => {
            eprintln!("warning: audio output unavailable: {err}");
            let error = output_error.map_or_else(
                || err.clone(),
                |requested| format!("{requested}; default output also failed: {err}"),
            );
            failed_output_handles(
                &effective_config,
                runtime_control,
                generation,
                diagnostics,
                error,
            )
        }
    }
}

fn failed_output_handles(
    config: &AudioConfig,
    runtime_control: AudioRuntimeControl,
    generation: u64,
    diagnostics: AudioDiagnostics,
    error: String,
) -> AudioRuntimeHandles {
    let (command_tx, _command_rx) = runtime_channel(config.command_queue_capacity);
    AudioRuntimeHandles {
        command_tx,
        clock: Arc::new(DspClock::new(config.sample_rate)),
        diagnostics,
        reclaim_rx: ReclaimReceiver::empty(),
        runtime_control,
        generation,
        effective_config: config.clone(),
        output: None,
        output_error: Some(error),
    }
}

/// Open the output `config` names and, on native hosts, the stream driver
/// that feeds it.
fn open_process_output(
    config: &AudioConfig,
    diagnostics: &AudioDiagnostics,
    runtime_control: &AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<(OutputLifetime, acacia_audio_device::output::OutputResources), String> {
    let (stream, resources) = acacia_audio_device::output::open_output(
        config,
        diagnostics.clone(),
        runtime_control.clone(),
        clock,
    )?;
    #[cfg(not(target_arch = "wasm32"))]
    runtime_control
        .stream_driver(
            config.max_stream_voices as usize,
            diagnostics.clone(),
            resources.reclaims.clone(),
            Arc::clone(&resources.clock),
            runtime_control
                .render_resources()
                .expect("opened renderer")
                .limits,
        )
        .map_err(|error| error.to_string())?;
    Ok((stream, resources))
}

/// Replace the owned device while preserving its renderer. A failed
/// replacement leaves the old device and all runtime handles intact.
/// Without an existing runtime, initialize one on the supplied clock.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reopen_output(
    control: &AudioRuntimeControl,
    generation: u64,
    config: &AudioConfig,
    clock: Arc<DspClock>,
) -> Result<AudioRuntimeHandles, String> {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    if let Some(runtime) = process.as_mut() {
        if !owns(runtime, control, generation) {
            return Err("the audio output belongs to another runtime".to_string());
        }
        let opened = runtime.output.switch_device(config);
        // The owner processes requests in order. A queued recovery may have
        // succeeded before a manual request that then failed; retain that
        // actual output instead of discarding its completion and stale metadata.
        if let Some(super::recovery::RecoveryEvent::Restored(output)) =
            runtime.recovery.poll(std::time::Instant::now(), false, || {
                unreachable!("a healthy poll cannot start recovery")
            })
        {
            runtime.handles.effective_config.output_backend = Some(output.format.backend);
            runtime.handles.output_error = None;
            runtime.handles.output = Some(output.format);
            runtime.handles.effective_config.output_device = output.device;
        }
        runtime.recovery.reset();
        let format = opened.inspect_err(|error| {
            runtime.handles.output_error = Some(error.clone());
        })?;
        runtime.handles.output_error = None;
        runtime.handles.effective_config.output_mode =
            acacia_audio_mixer::AudioOutputMode::Realtime;
        runtime.handles.effective_config.output_backend = Some(format.backend);
        runtime.handles.output = Some(format);
        runtime.handles.effective_config.output_device = config.output_device.clone();
        return Ok(runtime.handles.clone());
    }
    let runtime_control = AudioRuntimeControl::new(control.memory.clone());
    runtime_control
        .output_selection_supported
        .store(true, std::sync::atomic::Ordering::Release);
    let generation = runtime_control.begin_generation();
    let diagnostics = AudioDiagnostics::default();
    let (stream, resources) =
        open_process_output(config, &diagnostics, &runtime_control, Some(clock))?;
    let mut effective_config = config.clone();
    effective_config.sample_rate = resources.clock.sample_rate();
    if let Some(format) = &resources.format {
        effective_config.output_backend = Some(format.backend);
    }
    let handles = AudioRuntimeHandles {
        command_tx: resources.commands,
        clock: resources.clock,
        diagnostics,
        reclaim_rx: resources.reclaims,
        runtime_control,
        generation,
        effective_config,
        output: resources.format,
        output_error: None,
    };
    *process = Some(ProcessRuntime {
        handles: handles.clone(),
        output: stream,
        recovery: Default::default(),
    });
    Ok(handles)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn select_web_output(
    control: &AudioRuntimeControl,
    generation: u64,
    device: Option<String>,
    name: String,
) -> Result<(), String> {
    let process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    let runtime = process
        .as_ref()
        .filter(|runtime| owns(runtime, control, generation))
        .ok_or_else(|| "the browser output belongs to no current runtime".to_string())?;
    runtime.output.select_device(generation, device, name)
}

#[cfg(target_arch = "wasm32")]
fn update_selection(
    runtime: &mut ProcessRuntime,
) -> Option<acacia_audio_device::output::WebOutputChange> {
    let completion = runtime.output.take_selection()?;
    runtime.handles.output = completion.format.clone();
    runtime.handles.output_error = completion.error.clone();
    runtime.handles.effective_config.output_device = completion.device.clone();
    Some(completion)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn poll_web_selection(
    control: &AudioRuntimeControl,
    generation: u64,
) -> Option<acacia_audio_device::output::WebOutputChange> {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    update_selection(
        process
            .as_mut()
            .filter(|runtime| owns(runtime, control, generation))?,
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn poll_output_recovery(
    control: &AudioRuntimeControl,
    generation: u64,
    config: &AudioConfig,
) -> Option<super::recovery::RecoveryEvent> {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    let runtime = process
        .as_mut()
        .filter(|runtime| owns(runtime, control, generation))?;
    if acacia_audio_device::session::Session::for_clock(&runtime.handles.clock).suspended() {
        return None;
    }
    runtime.handles.effective_config.output_fallback_backend = config.output_fallback_backend;
    let result = runtime.recovery.poll(
        std::time::Instant::now(),
        runtime.output.has_error(),
        || {
            runtime
                .output
                .begin_recovery(&runtime.handles.effective_config)
        },
    );
    if let Some(super::recovery::RecoveryEvent::Restored(output)) = &result {
        runtime.handles.output_error = None;
        runtime.handles.effective_config.output_backend = Some(output.format.backend);
        runtime.handles.output = Some(output.format.clone());
        runtime.handles.effective_config.output_device = output.device.clone();
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn has_runtime(control: &AudioRuntimeControl, generation: u64) -> bool {
    PROCESS_AUDIO_RUNTIME
        .lock()
        .expect("process audio runtime")
        .as_ref()
        .is_some_and(|runtime| owns(runtime, control, generation))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn current_output(
    control: &AudioRuntimeControl,
    generation: u64,
) -> Option<acacia_audio_device::output::RecoveredOutput> {
    let process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    let runtime = process
        .as_ref()
        .filter(|runtime| owns(runtime, control, generation) && !runtime.output.has_error())?;
    Some(acacia_audio_device::output::RecoveredOutput {
        format: runtime.handles.output.clone()?,
        device: runtime.handles.effective_config.output_device.clone(),
    })
}

// Compare the installed owner's generation: request_stop_all may already
// have advanced the control generation before the shutdown hook runs.
fn owns(runtime: &ProcessRuntime, control: &AudioRuntimeControl, generation: u64) -> bool {
    runtime.handles.generation == generation
        && runtime.handles.runtime_control.is_same_runtime(control)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn refresh_output_route(
    control: &AudioRuntimeControl,
    generation: u64,
) -> Option<acacia_audio_device::AudioOutputFormat> {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    let runtime = process
        .as_mut()
        .filter(|runtime| owns(runtime, control, generation) && !runtime.output.has_error())?;
    let route = runtime.output.current_route()?;
    let format = runtime.handles.output.as_mut()?;
    format.device_id = route.id;
    format.device_name = route.name;
    format.buffering = route.buffering;
    Some(format.clone())
}

pub(super) fn set_output_mode(
    control: &AudioRuntimeControl,
    generation: u64,
    mode: acacia_audio_mixer::AudioOutputMode,
    config: &AudioConfig,
) -> Result<Option<acacia_audio_device::output::OutputModeChange>, String> {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    let runtime = process
        .as_mut()
        .filter(|runtime| owns(runtime, control, generation))
        .ok_or_else(|| "audio has no current output runtime".to_owned())?;
    let change = runtime.output.set_mode(mode, config)?;
    if let Some(change) = &change {
        runtime.handles.output = change.format.clone();
        runtime.handles.output_error = None;
        runtime.handles.effective_config.output_mode = mode;
        if let Some(format) = &change.format {
            runtime.handles.effective_config.output_backend = Some(format.backend);
        }
        #[cfg(not(target_arch = "wasm32"))]
        runtime.recovery.reset();
    }
    Ok(change)
}

/// Stop the output thread and the streams that fed it.
fn close_runtime(control: &AudioRuntimeControl, runtime: ProcessRuntime) {
    // Keep initialization serialized with teardown. The output thread only
    // touches its runtime control and never takes the process mutex.
    drop(runtime.output);
    #[cfg(not(target_arch = "wasm32"))]
    control.shutdown_streams();
    control
        .autoplay_resumed
        .store(false, std::sync::atomic::Ordering::Release);
    drain_reclaims(&runtime.handles.reclaim_rx);
}

pub(super) fn retire_runtime(control: &AudioRuntimeControl, generation: u64) {
    control.retire(generation);
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    if process
        .as_ref()
        .is_some_and(|runtime| owns(runtime, control, generation))
    {
        close_runtime(control, process.take().expect("matched runtime"));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/plugin/process_recovery.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/plugin/runtime_memory.rs"]
pub(crate) mod memory_tests;
