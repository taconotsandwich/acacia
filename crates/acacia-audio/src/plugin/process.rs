use super::*;

static PROCESS_AUDIO_RUNTIME: Mutex<Option<AudioRuntimeHandles>> = Mutex::new(None);

pub(super) fn process_lifetime_audio_runtime(config: &AudioConfig) -> AudioRuntimeHandles {
    let mut process = PROCESS_AUDIO_RUNTIME.lock().expect("process audio runtime");
    if let Some(runtime) = process.as_mut() {
        runtime.generation = runtime.runtime_control.begin_generation();
        let resources = runtime
            .runtime_control
            .render_resources()
            .expect("installed audio resources");
        let effective = &runtime.effective_config;
        let (command_tx, command_rx) = runtime_channel(effective.command_queue_capacity);
        let graph = AudioMixer::reset_graph(effective, &resources).expect("installed audio graph");
        runtime
            .runtime_control
            .updates
            .publish(runtime.generation, command_rx, graph);
        runtime.command_tx = command_tx;
        return runtime.clone();
    }

    let runtime_control = AudioRuntimeControl::new();
    let generation = runtime_control.begin_generation();
    let diagnostics = AudioDiagnostics::default();
    let mut effective_config = config.clone();
    let opened = AudioOutputStream::open(config, diagnostics.clone(), runtime_control.clone())
        .and_then(|(stream, resources)| {
            #[cfg(not(target_arch = "wasm32"))]
            runtime_control
                .stream_driver(
                    config.max_stream_voices as usize,
                    diagnostics.clone(),
                    resources.reclaims.clone(),
                )
                .map_err(|error| error.to_string())?;
            Ok((stream, resources))
        });
    match opened {
        Ok((stream, resources)) => {
            effective_config.sample_rate = resources.clock.sample_rate();
            stream.install_process_lifetime();
            let runtime = AudioRuntimeHandles {
                command_tx: resources.commands,
                clock: resources.clock,
                diagnostics,
                reclaim_rx: resources.reclaims,
                runtime_control,
                generation,
                effective_config,
            };
            *process = Some(runtime.clone());
            runtime
        }
        Err(err) => {
            eprintln!("warning: audio output unavailable: {err}");
            let (command_tx, _command_rx) = runtime_channel(config.command_queue_capacity);
            let (_reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
            AudioRuntimeHandles {
                command_tx,
                clock: Arc::new(DspClock::new(config.sample_rate)),
                diagnostics,
                reclaim_rx,
                runtime_control,
                generation,
                effective_config,
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn reclaim_receiver() -> Result<Option<ReclaimReceiver>, String> {
    Ok(PROCESS_AUDIO_RUNTIME
        .lock()
        .map_err(|_| "process audio runtime lock poisoned".to_string())?
        .as_ref()
        .map(|runtime| runtime.reclaim_rx.clone()))
}
