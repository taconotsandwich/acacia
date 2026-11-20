use super::*;

fn config() -> AudioConfig {
    AudioConfig {
        buffer_size: 8,
        physical_voices: 2,
        virtual_voices: 4,
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    }
}

#[test]
fn late_output_refusal_preserves_inherited_pause_clock_and_latency() {
    let config = config();
    let probe = AudioRuntimeControl::new(Default::default());
    let prepared = acacia_audio_device::output::runtime::prepare(
        acacia_audio_device::output::runtime::OutputPlatform::Native,
        &config,
        8,
        1,
        AudioDiagnostics::default(),
        probe.clone(),
        None,
    )
    .unwrap();
    let required = probe.memory.usage(None).reserved_bytes;
    drop(prepared);

    let control = AudioRuntimeControl::new(Default::default());
    control.memory.set_limit(None, required - 1).unwrap();
    let clock = Arc::new(DspClock::new(48_000));
    clock.advance_rendered(77);
    clock.set_output_latency_frames(123);
    let capture_epoch = acacia_audio_device::session::Session::for_clock(&clock).capture_epoch();
    clock.set_paused(true);
    assert!(
        acacia_audio_device::output::runtime::prepare(
            acacia_audio_device::output::runtime::OutputPlatform::Native,
            &config,
            8,
            1,
            AudioDiagnostics::default(),
            control.clone(),
            Some(clock.clone()),
        )
        .is_err()
    );
    assert!(clock.is_paused());
    assert!(!clock.manual_output());
    assert_eq!(
        acacia_audio_device::session::Session::for_clock(&clock).capture_epoch(),
        capture_epoch
    );
    assert_eq!(clock.current_samples(), 77);
    assert_eq!(clock.output_latency_frames(), 123);
    assert_eq!(control.memory.usage(None).reserved_bytes, 0);
}

#[test]
fn warming_uninstalled_output_keeps_updates_callbacks_and_clock_private() {
    let config = config();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let clock = Arc::new(DspClock::new(48_000));
    clock.advance_rendered(77);
    clock.set_output_latency_frames(123);
    let capture_epoch = acacia_audio_device::session::Session::for_clock(&clock).capture_epoch();
    let prepared = acacia_audio_device::output::runtime::prepare(
        acacia_audio_device::output::runtime::OutputPlatform::Native,
        &config,
        8,
        1,
        AudioDiagnostics::default(),
        control.clone(),
        Some(clock.clone()),
    )
    .unwrap();
    assert!(!clock.manual_output());
    assert_eq!(
        acacia_audio_device::session::Session::for_clock(&clock).capture_epoch(),
        capture_epoch
    );
    let (_sender, receiver) = runtime_channel(8);
    let graph = acacia_audio_mixer::mixer::graph::BusGraph::from_config(
        &config,
        &crate::RenderLimits::new(8, 1),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    control.updates.publish(generation, receiver, graph);
    prepared.access.producer.lock().unwrap().pump();
    assert!(control.updates.take().is_some());
    assert_eq!(clock.output_latency_frames(), 123);

    let consumer = &prepared.access.consumer;
    consumer.activate(
        501,
        acacia_audio_device::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &control.memory,
    )
    .unwrap();
    let mut output = [1.0; 8];
    assert_eq!(consumer.render(501, &mut adapter, &mut output), 0);
    assert_eq!(output, [0.0; 8]);
    assert_eq!(clock.current_samples(), 77);
    clock.set_paused(true);
    drop(prepared);
    assert!(clock.is_paused());
    assert!(!clock.manual_output());
    assert_eq!(
        acacia_audio_device::session::Session::for_clock(&clock).capture_epoch(),
        capture_epoch
    );
    assert_eq!(clock.current_samples(), 77);
    assert_eq!(clock.output_latency_frames(), 123);
}
