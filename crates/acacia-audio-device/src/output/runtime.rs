use super::*;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
test_access! {

pub(super) enum OutputPlatform {
    Native,
    Web { device_rate: Option<u32> },
}
}

impl OutputPlatform {
    pub(super) fn current(device_rate: Option<u32>) -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Web { device_rate }
        } else {
            Self::Native
        }
    }
}
test_access! {

pub(super) struct PreparedRuntime {
    pub(super) access: Arc<OutputAccess>,
    pub(super) commands: RuntimeSender<RuntimeAudioCommand>,
    pub(super) reclaims: ReclaimReceiver,
}
}

test_access! {

pub(super) fn prepare(
    platform: OutputPlatform,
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
    let block_frames = match platform {
        OutputPlatform::Native => config.buffer_size as usize,
        OutputPlatform::Web { device_rate } => {
            // Both queued blocks cover a 10 ms browser callback burst. The
            // transport uses mixer frames, including when the device resamples.
            let burst_frames = (config.sample_rate as usize).div_ceil(100);
            let lookahead = match device_rate {
                Some(rate) => acacia_audio_core::resample::filter_lookahead(
                    f64::from(config.sample_rate),
                    rate,
                    0.0,
                ),
                // A manual output may later open a device at another rate.
                None => acacia_audio_core::resample::filter_lookahead(
                    f64::from(config.sample_rate),
                    config.sample_rate,
                    1.0,
                ),
            };
            (config.buffer_size as usize).max((burst_frames + lookahead).next_power_of_two())
        }
    };
    let (producer, consumer, clock) = prepared::RenderProducer::new(
        mixer,
        receiver,
        reclaims.clone(),
        control.clone(),
        block_frames,
        max_frames,
        channels,
    )
    .map_err(|error| error.to_string())?;
    let consumer = device::DeviceConsumer::new(
        consumer,
        acacia_audio_mixer::pcm::AudioPcmFormat {
            sample_rate: config.sample_rate,
            channels: channels as u16,
        },
        diagnostics,
        crate::session::Session::for_clock(&clock).clone(),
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
}
