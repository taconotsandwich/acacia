use super::*;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::voice::source::VoiceSource;

fn config(frames: u32, channels: u16) -> AudioConfig {
    AudioConfig {
        output_mode: AudioOutputMode::Manual,
        buffer_size: frames,
        physical_voices: 2,
        virtual_voices: 4,
        mix_layout: Some(acacia_audio_core::SpeakerLayout::for_channels(channels).unwrap()),
        ..Default::default()
    }
}

#[test]
fn refused_output_replacement_preserves_published_resources_and_playback() {
    let original = config(8, 1);
    let replacement = config(32, 2);
    let probe = AudioRuntimeControl::new(Default::default());
    let (measured, _) = AudioOutputStream::open(
        &replacement,
        AudioDiagnostics::default(),
        probe.clone(),
        None,
    )
    .unwrap();
    let required = probe.memory.usage(None).reserved_bytes;
    let probe_memory = probe.memory.clone();
    drop(measured);
    let retained = probe_memory.usage(None).reserved_bytes;
    assert!(retained > 0 && retained < required);
    drop(probe);
    assert_eq!(probe_memory.usage(None).reserved_bytes, 0);
    // A replacement reuses the live runtime's already admitted coefficient table.
    let required = required - {
        let memory = acacia_audio_core::AudioMemory::default();
        let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
        memory.usage(None).reserved_bytes
    };

    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (stream, resources) = AudioOutputStream::open(
        &original,
        AudioDiagnostics::default(),
        control.clone(),
        None,
    )
    .unwrap();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: (0..64).map(|frame| frame as f32).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    let previous = control.render_resources().unwrap();
    let before = control.memory.usage(None).reserved_bytes;
    control
        .memory
        .set_limit(None, before + required - 1)
        .unwrap();
    let mut output = [0.0; 3];
    stream.access.render_into(&mut output).unwrap();
    assert_eq!(output, [0.0, 1.0, 2.0]);

    assert!(
        AudioOutputStream::open(
            &replacement,
            AudioDiagnostics::default(),
            control.clone(),
            Some(resources.clock.clone()),
        )
        .is_err()
    );
    assert_eq!(control.memory.usage(None).reserved_bytes, before);
    let retained = control.render_resources().unwrap();
    assert!(Arc::ptr_eq(&retained.meters, &previous.meters));
    assert!(Arc::ptr_eq(&retained.mix_layout, &previous.mix_layout));
    assert_eq!(retained.limits, previous.limits);
    assert!(Arc::ptr_eq(
        &control.output_access().unwrap(),
        &stream.access
    ));
    assert_eq!(resources.clock.current_samples(), 3);
    stream.access.render_into(&mut output).unwrap();
    assert_eq!(output, [3.0, 4.0, 5.0]);

    control.memory.set_limit(None, before + required).unwrap();
    let (next, _) = AudioOutputStream::open(
        &replacement,
        AudioDiagnostics::default(),
        control.clone(),
        Some(resources.clock.clone()),
    )
    .unwrap();
    let published = control.render_resources().unwrap();
    assert_eq!(published.limits.max_frames, 32);
    assert_eq!(published.limits.out_channels, 2);
    assert!(!Arc::ptr_eq(&published.meters, &previous.meters));
    assert!(Arc::ptr_eq(&control.output_access().unwrap(), &next.access));
    assert_eq!(resources.clock.current_samples(), 6);
    drop(next);
    drop(stream);
    let memory = control.memory.clone();
    assert!(memory.usage(None).reserved_bytes > 0);
    drop((previous, retained, published, control));
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(resources);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn discarded_prepared_output_does_not_publish_temporary_runtime_handles() {
    let control = AudioRuntimeControl::new(Default::default());
    let candidate = crate::output::runtime::prepare(
        crate::output::runtime::OutputPlatform::Native,
        &config(32, 2),
        32,
        2,
        AudioDiagnostics::default(),
        control.clone(),
        None,
    )
    .unwrap();
    assert!(control.render_resources().is_none());
    assert!(control.output_access().is_none());
    drop(candidate);
    assert_eq!(control.memory.usage(None).reserved_bytes, 0);

    let (installed, _) = AudioOutputStream::open(
        &config(8, 1),
        AudioDiagnostics::default(),
        control.clone(),
        None,
    )
    .unwrap();
    let resources = control.render_resources().unwrap();
    let before = control.memory.usage(None).reserved_bytes;
    let candidate = crate::output::runtime::prepare(
        crate::output::runtime::OutputPlatform::Native,
        &config(32, 2),
        32,
        2,
        AudioDiagnostics::default(),
        control.clone(),
        None,
    )
    .unwrap();
    assert!(Arc::ptr_eq(
        &control.render_resources().unwrap().meters,
        &resources.meters
    ));
    assert!(Arc::ptr_eq(
        &control.output_access().unwrap(),
        &installed.access
    ));
    drop(candidate);
    assert_eq!(control.memory.usage(None).reserved_bytes, before);
    installed.access.render_into(&mut [0.0; 8]).unwrap();
    assert_eq!(installed.access.clock.current_samples(), 8);
}
