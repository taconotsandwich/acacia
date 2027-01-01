use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::backend::AudioBackendInternal;
use acacia_audio_mixer::state::RuntimeAudioCommand;

fn format() -> AudioOutputFormat {
    AudioOutputFormat {
        buffering: Default::default(),
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        device_id: "test:output".into(),
        device_name: "Output".into(),
        sample_rate: 44_100,
        channels: 2,
    }
}

#[test]
fn recovery_defaults_to_the_requested_backend_when_a_device_disappears() {
    for selected in [None, Some(acacia_audio_mixer::backend::AudioBackend::Wasapi)] {
        let config = AudioMixerSettings {
            output_backend: selected,
            output_device: Some("wasapi:missing".into()),
            ..Default::default()
        };
        let mut attempts = 0;
        let output = recover(&config, |requested| {
            attempts += 1;
            if requested.output_device.is_some() {
                Err(OutputError::Platform("disconnected".into()))
            } else {
                assert_eq!(
                    requested.output_backend,
                    Some(acacia_audio_mixer::backend::AudioBackend::Wasapi)
                );
                Ok(AudioOutputFormat {
                    buffering: Default::default(),
                    backend: acacia_audio_mixer::backend::AudioBackend::Wasapi,
                    ..format()
                })
            }
        })
        .unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(output.format.backend, acacia_audio_mixer::backend::AudioBackend::Wasapi);
    }
}

#[test]
fn recovery_tries_the_selected_device_then_the_default_and_keeps_configuration() {
    let config = AudioMixerSettings {
        output_device: Some("test:missing".into()),
        buffer_size: 128,
        ..Default::default()
    };
    let mut attempts = Vec::new();
    let output = recover(&config, |requested| {
        attempts.push(requested.output_device.clone());
        assert_eq!(requested.buffer_size, 128);
        assert_eq!(requested.sample_rate, 48_000);
        if requested.output_device.is_some() {
            Err(OutputError::Platform("disconnected".into()))
        } else {
            Ok(format())
        }
    })
    .unwrap();
    assert_eq!(attempts, [Some("test:missing".into()), None]);
    assert_eq!(output.device, None);
    assert_eq!(output.format.sample_rate, 44_100);
    let mut attempts = 0;
    let output = recover(&config, |_| {
        attempts += 1;
        Ok(format())
    })
    .unwrap();
    assert_eq!(attempts, 1);
    assert_eq!(output.device, config.output_device);
}

#[test]
fn recovery_reports_both_failures_and_never_retries_the_default_twice() {
    let config = AudioMixerSettings {
        output_device: Some("test:missing".into()),
        ..Default::default()
    };
    let result = recover(&config, |requested| {
        Err(OutputError::Platform(
            if requested.output_device.is_some() {
                "gone"
            } else {
                "no default"
            }
            .into(),
        ))
    });
    assert!(matches!(
        &result,
        Err(OutputError::RecoveryFailed(selection))
            if matches!(
                selection.as_ref(),
                acacia_audio_mixer::config::output::OutputSelectionError::DefaultFailed { .. }
            )
    ));
    let message = result.err().unwrap().to_string();
    assert!(message.contains("gone") && message.contains("no default"), "{message}");
    let mut attempts = 0;
    assert!(
        recover(&AudioMixerSettings::default(), |_| {
            attempts += 1;
            Err(OutputError::Platform("unavailable".into()))
        })
        .is_err()
    );
    assert_eq!(attempts, 1);
}

#[test]
#[ignore = "requires a real default audio output device; injects device failure"]
fn output_owner_recovers_an_injected_loss_on_real_hardware_without_losing_a_voice() {
    let config = AudioMixerSettings {
        output_backend: Some(acacia_audio_mixer::backend::AudioBackend::from_host(cpal::default_host().id()).unwrap()),
        buffer_size: 256,
        physical_voices: 2,
        ..Default::default()
    };
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (owner, resources) =
        OutputLifetime::open(config.clone(), AudioDiagnostics::default(), control.clone(), None).unwrap();
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::default();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: acacia_audio_mixer::command::AudioCommand::PlayVoice {
                voice_id: acacia_audio_core::AudioVoiceId::from_raw(1),
                source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
                clip_data: vec![0.0; 96_000].into(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: acacia_audio_mixer::command::VoiceStart {
                    looping: true,
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        })
        .unwrap();

    crate::workloads::wait::wait_until("output did not start the voice", None, || {
        (monitor.played_seconds() != 0.0).then_some(())
    });
    let before = resources.clock.current_samples();
    let played = monitor.played_seconds();
    owner.consumer.fail_active_device();
    assert!(owner.has_error());
    let missing = AudioMixerSettings {
        output_device: Some("acacia-test:disconnected".into()),
        ..config
    };
    let pending = owner.begin_recovery(&missing).unwrap();
    // A manual request queued behind recovery must leave its successful
    // default fallback alive even when the manual device cannot open.
    assert!(owner.switch_device(&missing).is_err());
    let recovered = pending.try_recv().unwrap().unwrap();
    eprintln!("backend recovery: {:?} -> {:?}", resources.format, recovered.format);
    assert_eq!(Some(recovered.format.backend), config.output_backend);
    assert_eq!(recovered.device, None);
    assert_eq!(recovered.format.device_id, resources.format.as_ref().unwrap().device_id);
    assert!(!owner.has_error());

    crate::workloads::wait::wait_until("recovery did not complete", None, || {
        ((resources.clock.current_samples() > before) && (monitor.played_seconds() > played)).then_some(())
    });
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Playing);
    assert_eq!(control.current_generation(), generation);
    let owner_stopped = Arc::downgrade(&owner.consumer);
    drop(owner);
    let stopped = resources.clock.current_samples();

    crate::workloads::wait::wait_until("output owner retained callbacks", None, || {
        (owner_stopped.upgrade().is_none()).then_some(())
    });
    assert_eq!(resources.clock.current_samples(), stopped);
}
