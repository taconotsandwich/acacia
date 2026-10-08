use super::*;

pub(super) struct PreparedRuntime {
    pub(super) access: Arc<OutputAccess>,
    pub(super) commands: RuntimeSender,
    pub(super) reclaims: ReclaimReceiver,
}

pub(super) fn prepare(
    config: &AudioConfig,
    max_frames: usize,
    device_channels: usize,
    diagnostics: AudioDiagnostics,
    control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<PreparedRuntime, String> {
    let mut config = config.clone();
    if let Some(clock) = &clock {
        config.sample_rate = clock.sample_rate();
    }
    config.validate().map_err(|error| error.to_string())?;
    let channels = config.resolved_mix_layout(device_channels).channels();
    let (commands, receiver) = runtime_channel(config.command_queue_capacity);
    let (reclaim, reclaims) = reclaim_channel(config.virtual_voices as usize, &control.memory)
        .map_err(|error| error.to_string())?;
    let mut mixer =
        MixerEngine::new_realtime(&config, diagnostics.clone(), reclaim, &control.memory)
            .map_err(|error| error.to_string())?;
    if let Some(clock) = clock {
        mixer.clock = clock;
    }
    let (producer, consumer, clock) = prepared::RenderProducer::new(
        mixer,
        receiver,
        reclaims.clone(),
        control.clone(),
        &config,
        max_frames,
        channels,
    )
    .map_err(|error| error.to_string())?;
    let consumer = device::DeviceConsumer::new(
        consumer,
        crate::AudioPcmFormat {
            sample_rate: config.sample_rate,
            channels: channels as u16,
        },
        diagnostics,
        clock.session.clone(),
        &control.memory,
    )
    .map_err(|error| error.to_string())?;
    let access = OutputAccess::new(producer, consumer, clock).map_err(|error| error.to_string())?;
    Ok(PreparedRuntime {
        access,
        commands,
        reclaims,
    })
}
