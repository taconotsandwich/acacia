use std::panic::{RefUnwindSafe, UnwindSafe};

#[test]
fn public_clock_types_keep_their_unwind_safety_bounds() {
    fn compatible<T: UnwindSafe + RefUnwindSafe>() {}
    compatible::<crate::DspClock>();
    compatible::<crate::AudioClock>();
    compatible::<crate::AudioPlayOptions>();
    compatible::<acacia_audio_voice::voice::stream::StreamingVoiceConsumer>();
    fn unwind<T: UnwindSafe>() {}
    unwind::<crate::AudioPcmSubscription>();
}

#[test]
fn public_control_signatures_use_audio_state() {
    use crate::engine::AudioState;
    use crate::{AudioError, AudioScheduledTime, BeatClock, Quantization};
    use acacia_audio_device::processor::AudioProcessorRegistry;
    use acacia_audio_mixer::{
        processor::plugin::AudioPluginId, processor::registry::AudioProcessor, processor::registry::AudioProcessorId,
    };
    use acacia_audio_plugin_api as sdk;
    let _: fn(&mut BeatClock, &AudioState, f64) -> Result<AudioScheduledTime, AudioError> = BeatClock::schedule_beat;
    let _: fn(&mut BeatClock, &AudioState, Quantization) -> Result<AudioScheduledTime, AudioError> =
        BeatClock::schedule_quantized;
    let _: unsafe fn(
        &mut AudioProcessorRegistry,
        &mut AudioState,
        &std::path::Path,
    ) -> Result<AudioPluginId, AudioError> = AudioProcessorRegistry::load_plugin;
    let _: unsafe fn(
        &mut AudioProcessorRegistry,
        &mut AudioState,
        &str,
        &sdk::FfiAudioSpatializerDescriptor,
    ) -> Result<AudioProcessorId, AudioError> = AudioProcessorRegistry::register_spatializer;
    let _: fn(&mut AudioProcessorRegistry, &mut AudioState, AudioPluginId) -> Result<(), AudioError> =
        AudioProcessorRegistry::unload_plugin;
    let _: fn(&mut AudioProcessorRegistry, &mut AudioState, AudioProcessorId) -> Result<AudioProcessor, AudioError> =
        AudioProcessorRegistry::unregister;
    let _: fn(&crate::RecordedGraph) -> &crate::AudioSourceGraphDefinition = |graph| &graph.definition;
    type DspLookupRef<'a> = Option<&'a dyn acacia_audio_source_graph::AudioEffectLookup>;
    type InputPins = Result<Vec<acacia_audio_source_graph::AudioGraphNodePin>, AudioError>;
    let _: fn(&crate::SourceGraphNodeKind, DspLookupRef<'_>) -> InputPins = crate::SourceGraphNodeKind::input_pins;
}

#[test]
fn a_script_builds_a_modulator_and_retargets_it_with_the_script_module_alone() {
    use crate::script::{
        AudioBusId, AudioEffectKind, AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget,
        AudioModulator, AudioSendTap,
    };
    let lfo = AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Square,
        frequency_hz: 4.0,
        min: 0.0,
        max: 1.0,
        phase: 0.5,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    assert_eq!(lfo.target(), AudioModulationTarget::Volume);
    assert_eq!(lfo.combination(), AudioModulationCombination::Multiply);
    let send = AudioModulationTarget::SendLevel {
        bus: AudioBusId::MUSIC,
        tap: AudioSendTap::PreFader,
    };
    let retargeted = lfo.with_target(send).with_combination(AudioModulationCombination::Add);
    assert_eq!(retargeted.target(), send);
    assert_eq!(retargeted.combination(), AudioModulationCombination::Add);
    let effect = AudioModulationTarget::EffectParameter {
        slot: 1,
        parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::LowPass, 0),
        amount: 0.25,
    };
    let sidechain = AudioModulator::Sidechain {
        key_bus: AudioBusId::VOICE,
        floor_db: -48.0,
        ceiling_db: 0.0,
        attack_seconds: 0.01,
        release_seconds: 0.1,
        min: 0.0,
        max: 1.0,
        inverted: true,
        target: effect,
        combination: AudioModulationCombination::Replace,
    };
    assert_eq!(sidechain.target(), effect);
    assert!(matches!(sidechain, AudioModulator::Sidechain { inverted: true, .. }));
}

/// What a script reads out of an audio error, naming only items of the script
/// module and `std`.
fn script_reading(error: &crate::script::AudioError) -> String {
    use crate::script::{AudioError, AudioInputPermission, AudioMemoryCategory};
    match error {
        AudioError::MemoryBudget {
            category,
            requested,
            available,
        } => {
            let category: &Option<AudioMemoryCategory> = category;
            format!("budget {category:?} {requested} {available}")
        }
        AudioError::UnsupportedFormat(format) => format!("format {format}"),
        AudioError::Decode(reason) => format!("decode {reason}"),
        AudioError::SeekOutOfRange { requested, total } => format!("seek {requested} {total}"),
        AudioError::IO(error) => format!("io {:?}", error.kind()),
        AudioError::NoVoiceSlot => "no voice slot".into(),
        AudioError::InvalidBus(bus) => format!("bus {bus}"),
        AudioError::InvalidClipMetadata => "clip metadata".into(),
        AudioError::TooManyChannels { channels, max_channels } => format!("channels {channels} {max_channels}"),
        AudioError::SampleRateRatioExceeded { ratio, max_ratio } => format!("ratio {ratio} {max_ratio}"),
        AudioError::CommandQueueFull => "queue full".into(),
        AudioError::InvalidParameter { name, reason } => format!("parameter {name} {reason}"),
        AudioError::InvalidEvent(reason) => format!("event {reason}"),
        AudioError::InvalidGraph(text) => {
            let text: &String = text;
            format!("graph {text}")
        }
        AudioError::Device(reason) => format!("device {reason}"),
        AudioError::DeviceLost(reason) => format!("device lost {reason}"),
        AudioError::InputPermission(permission) => {
            let permission: &AudioInputPermission = permission;
            format!("permission {permission}")
        }
        _ => unreachable!("the test makes no other error"),
    }
}

#[test]
fn a_script_names_the_audio_error_and_reads_every_variant() {
    use crate::script::{AudioError, AudioInputPermission, AudioMemoryCategory};
    use acacia_audio_core::GraphErrorInternal;
    let refused_graph = crate::GraphError::new(Some(3), Some("in"), "not connected");
    for (error, reading) in [
        (
            AudioError::MemoryBudget {
                category: Some(AudioMemoryCategory::Streams),
                requested: 64,
                available: 16,
            },
            "budget Some(Streams) 64 16",
        ),
        (AudioError::UnsupportedFormat("tracker".into()), "format tracker"),
        (AudioError::Decode("truncated".into()), "decode truncated"),
        (
            AudioError::SeekOutOfRange {
                requested: 96,
                total: 48,
            },
            "seek 96 48",
        ),
        (
            AudioError::IO(std::io::Error::from(std::io::ErrorKind::NotFound)),
            "io NotFound",
        ),
        (AudioError::NoVoiceSlot, "no voice slot"),
        (AudioError::InvalidBus("Ambience".into()), "bus Ambience"),
        (AudioError::InvalidClipMetadata, "clip metadata"),
        (
            AudioError::TooManyChannels {
                channels: 32,
                max_channels: 18,
            },
            "channels 32 18",
        ),
        (
            AudioError::SampleRateRatioExceeded {
                ratio: 9.0,
                max_ratio: 8.0,
            },
            "ratio 9 8",
        ),
        (AudioError::CommandQueueFull, "queue full"),
        (
            AudioError::InvalidParameter {
                name: "volume",
                reason: "must be finite",
            },
            "parameter volume must be finite",
        ),
        (AudioError::InvalidEvent("unknown group".into()), "event unknown group"),
        (
            AudioError::from(refused_graph),
            "graph source graph node 3 pin 'in': not connected",
        ),
        (AudioError::Device("no stream".into()), "device no stream"),
        (AudioError::DeviceLost("unplugged".into()), "device lost unplugged"),
        (
            AudioError::InputPermission(AudioInputPermission::Denied),
            "permission denied",
        ),
    ] {
        assert_eq!(script_reading(&error), reading);
    }
}
