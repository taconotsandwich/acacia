use std::panic::{RefUnwindSafe, UnwindSafe};

#[test]
fn public_clock_types_keep_their_unwind_safety_bounds() {
    fn compatible<T: UnwindSafe + RefUnwindSafe>() {}
    compatible::<crate::DspClock>();
    compatible::<crate::AudioClock>();
    compatible::<crate::PlayOptions>();
    compatible::<acacia_audio_voice::voice::stream::StreamingVoiceConsumer>();
    fn unwind<T: UnwindSafe>() {}
    unwind::<crate::AudioPcmSubscription>();
}

#[test]
fn public_control_signatures_use_audio_state() {
    use crate::{AudioError, AudioState, BeatClock, Quantization, ScheduledTime};
    use acacia_audio_device::processor::AudioProcessorRegistry;
    use acacia_audio_mixer::{
        processor::plugin::AudioPluginId, processor::registry::AudioProcessor,
        processor::registry::AudioProcessorId,
    };
    use acacia_audio_plugin_api as sdk;
    let _: fn(&mut BeatClock, &AudioState, f64) -> Result<ScheduledTime, AudioError> =
        BeatClock::schedule_beat;
    let _: fn(&mut BeatClock, &AudioState, Quantization) -> Result<ScheduledTime, AudioError> =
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
    let _: fn(
        &mut AudioProcessorRegistry,
        &mut AudioState,
        AudioPluginId,
    ) -> Result<(), AudioError> = AudioProcessorRegistry::unload_plugin;
    let _: fn(
        &mut AudioProcessorRegistry,
        &mut AudioState,
        AudioProcessorId,
    ) -> Result<AudioProcessor, AudioError> = AudioProcessorRegistry::unregister;
    let _: fn(&crate::RecordedGraph) -> &crate::SourceGraphDefinition = |graph| &graph.definition;
    let _: fn(
        &crate::SourceGraphNodeKind,
        Option<&acacia_audio_device::processor::AudioProcessors>,
    )
        -> Result<Vec<acacia_audio_mixer::source_graph::GraphNodePin>, crate::AudioError> =
        crate::SourceGraphNodeKind::input_pins;
}
