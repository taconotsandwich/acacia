use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal as _;
use acacia_audio_io::AudioInput;
use acacia_audio_io::AudioInputSession;
use acacia_audio_io::input::inspection::AudioInputInternal as _;
use acacia_audio_mixer::input::processing::AudioInputProcessingStatus;
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter};
use acacia_audio_mixer::input::types::AudioInputFormat;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::sync::Arc;

fn ring(capacity_frames: usize, channels: usize, clock: &Arc<DspClock>) -> (CaptureWriter, CaptureReader) {
    capture_ring(
        capacity_frames,
        channels,
        clock.sample_rate(),
        Arc::clone(clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

fn format(device_sample_rate: u32, device_channels: u16, sample_rate: u32, channels: u16) -> AudioInputFormat {
    AudioInputFormat::default()
        .with_buffering(Default::default())
        .with_device_id("test:mic")
        .with_device_name("Test Microphone")
        .with_device_sample_rate(device_sample_rate)
        .with_device_channels(device_channels)
        .with_capture_sample_rate(device_sample_rate)
        .with_capture_channels(device_channels)
        .with_sample_rate(sample_rate)
        .with_channels(channels)
}

#[test]
fn inspection_copies_input_state_without_consuming_pcm_notices_or_owners() {
    let config = acacia_audio_mixer::config::AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(32);
    let audio = acacia_audio_device::AudioState::new(tx, &config);
    let mixer = acacia_audio_device::AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let clock = audio.clock_handle();
    let (mut writer, reader) = ring(16, 1, &clock);
    let mut session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::default();
    acacia_audio_io::engine::track_input_session(&mut input, &session);
    clock.advance(u64::MAX - 1024);
    writer.write(&[0.1, 0.2, 0.3]);
    clock.set_manual_output(true);
    let snapshot = input.inspect();
    use acacia_audio_device::processor::AudioProcessors;
    use acacia_benchmark_support::audio_processor_fixture as test_fixture;
    use std::sync::atomic::Ordering;
    let counts = Arc::new(test_fixture::Counters::default());
    let parameters = test_fixture::parameters();
    let processors = AudioProcessors::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    // SAFETY: the fixture descriptor and its callbacks follow the SDK contract.
    let processor = unsafe {
        processors.lock().register_effect(
            "test processor",
            &test_fixture::descriptor(&counts, &parameters),
            &acacia_audio_core::AudioMemory::default(),
        )
    }
    .unwrap();
    let full = crate::AudioInspection::capture(&audio, &mixer, None, None)
        .with_input(Some(&input))
        .with_processors(Some(&processors));
    let metadata = &full.processors.as_ref().unwrap().factories[0];
    assert_eq!(metadata.id, processor);
    assert_eq!(metadata.parameters.len(), 4);
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    drop(processors);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    assert_eq!(metadata.parameters[3].name, "curve");
    assert_eq!(metadata.live_instances, 0);
    if let Ok(directory) = std::env::var("ACACIA_UPDATE_AUDIO_INSPECTION_FIXTURES") {
        std::fs::write(
            std::path::Path::new(&directory).join("audio-inspection-input.json"),
            full.to_json().unwrap(),
        )
        .unwrap();
    }
    assert_eq!(snapshot.permission, input.permission());
    let captured = &snapshot.sessions[0];
    assert_eq!(captured.id, session.id());
    assert!(captured.capturing);
    assert!(captured.suspended);
    assert_eq!(captured.available_frames, 3);
    assert_eq!(captured.position.consumed, 0);
    assert_eq!(captured.position.dsp_sample, u64::MAX - 1024);
    assert_eq!(captured.format.as_ref().unwrap().device_name, "Test Microphone");
    assert_eq!(captured.processing, Some(AudioInputProcessingStatus::default()));
    assert_eq!(session.available_frames(), 3);
    assert_eq!(Arc::strong_count(&session.state), 1);
    assert_eq!(session.read(&mut [0.0; 1]).unwrap().frames, 1);
    assert_eq!(snapshot.sessions[0].available_frames, 3);
    assert_eq!(input.inspect().sessions[0].position.consumed, 1);

    writer.shared().report_lost("unplugged".into());
    let _ = input.inspect();
    assert!(acacia_audio_io::engine::lock_input_session(&session).take_lost());
    assert!(!acacia_audio_io::engine::lock_input_session(&session).take_lost());
    let stopped = input.inspect();
    assert!(!stopped.sessions[0].capturing);
    assert_eq!(stopped.sessions[0].error.as_deref(), Some("unplugged"));
    drop(session);
    assert!(input.inspect().sessions.is_empty());
}
