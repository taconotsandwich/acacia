use acacia_audio_clock::{AudioSessionState, DspClock};
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use cpal::traits::{DeviceTrait, HostTrait};

use super::*;
use crate::AudioSessionReason;
use acacia_audio_core::VoiceId;
use acacia_audio_mixer::{backend::AudioBackend, command::AudioCommand, command::VoiceStart};
use acacia_audio_voice::{voice::monitor::PlaybackState, voice::source::VoiceSource};

fn wait(mut predicate: impl FnMut() -> bool) {
    crate::workloads::wait::wait_until("PHASE recovery acceptance timed out", None, || {
        (predicate()).then_some(())
    });
}

fn recover_output(owner: &OutputLifetime, config: &AudioConfig) -> Result<RecoveredOutput, String> {
    owner
        .begin_recovery(config)?
        .recv_timeout(Duration::from_secs(3))
        .expect("output owner did not finish recovery")
}

fn stopped_clock(owner: &OutputLifetime, clock: &DspClock) -> u64 {
    // This owner request is a barrier after the injected session transition.
    owner.current_route();
    let before = clock.current_samples();
    assert!(
        owner.current_route().is_none(),
        "suspended output still owns a route"
    );
    assert_eq!(clock.current_samples(), before);
    before
}

#[test]
#[ignore = "opens silent PHASE/CoreAudio output; injects session events in an acceptance app bundle"]
fn phase_owner_preserves_playback_through_session_recovery_and_explicit_fallback() {
    assert!(crate::output::phase::available());
    let sample_rate = cpal::default_host()
        .default_output_device()
        .unwrap()
        .default_output_config()
        .unwrap()
        .sample_rate();
    let config = AudioConfig {
        output_backend: Some(AudioBackend::Phase),
        sample_rate,
        buffer_size: 256,
        ..Default::default()
    };
    let diagnostics = AudioDiagnostics::default();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (owner, resources) =
        OutputLifetime::open(config.clone(), diagnostics.clone(), control.clone(), None).unwrap();
    let monitor = acacia_audio_voice::voice::monitor::VoiceMonitor::default();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: vec![0.0; sample_rate as usize].into(),
                clip_sample_rate: sample_rate,
                clip_channels: 1,
                start: VoiceStart {
                    looping: true,
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        })
        .unwrap();
    wait(|| monitor.played_seconds() > 0.05);
    let session = &crate::session::Session::for_clock(&resources.clock);

    session.interrupted(AudioSessionReason::Interruption);
    let paused = stopped_clock(&owner, &resources.clock);
    assert!(matches!(recover_output(&owner, &config), Err(error) if error.contains("suspended")));
    assert!(session.interruption_ended(false).is_none());
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(stopped_clock(&owner, &resources.clock), paused);
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
    wait(|| resources.clock.current_samples() > paused);
    assert!(!owner.has_error());

    for unavailable in [false, true] {
        session.route_changed(unavailable);
        let paused = stopped_clock(&owner, &resources.clock);
        assert!(owner.has_error());
        if unavailable {
            assert_eq!(session.state(), AudioSessionState::ResumeRequired);
            assert!(recover_output(&owner, &config).is_err());
            let revision = session.begin_resume().unwrap().unwrap();
            session.complete_resume(revision, Ok(()));
        }
        let recovered = recover_output(&owner, &config).unwrap();
        assert_eq!(recovered.format.backend, AudioBackend::Phase);
        assert_eq!(recovered.format.device_id, "phase:default");
        assert!(!owner.has_error());
        wait(|| resources.clock.current_samples() > paused);
    }

    session.media_services_lost();
    let paused = stopped_clock(&owner, &resources.clock);
    assert!(session.begin_resume().is_err());
    assert!(recover_output(&owner, &config).is_err());
    session.media_services_reset();
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(stopped_clock(&owner, &resources.clock), paused);
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
    assert_eq!(
        recover_output(&owner, &config).unwrap().format.backend,
        AudioBackend::Phase
    );
    wait(|| resources.clock.current_samples() > paused);

    // Inject a callback failure, then recover the actual PHASE stream.
    owner.consumer.fail_active_device();
    let paused = stopped_clock(&owner, &resources.clock);
    assert_eq!(
        recover_output(&owner, &config).unwrap().format.backend,
        AudioBackend::Phase
    );
    wait(|| resources.clock.current_samples() > paused);

    // A noncompiled backend is a deterministic open failure. Recovery uses the
    // real owner and CoreAudio stream, without a production fault-injection API.
    owner.consumer.fail_active_device();
    let paused = stopped_clock(&owner, &resources.clock);
    let mut unavailable = AudioConfig {
        output_backend: Some(AudioBackend::Wasapi),
        ..config.clone()
    };
    assert!(recover_output(&owner, &unavailable).is_err());
    assert_eq!(stopped_clock(&owner, &resources.clock), paused);
    unavailable.output_fallback_backend = Some(AudioBackend::CoreAudio);
    let recovered = recover_output(&owner, &unavailable).unwrap();
    assert_eq!(recovered.format.backend, AudioBackend::CoreAudio);
    assert_eq!(recovered.device, None);
    assert!(!owner.has_error());
    wait(|| resources.clock.current_samples() > paused);
    assert_eq!(
        owner.switch_device(&config).unwrap().backend,
        AudioBackend::Phase
    );

    let played = monitor.played_seconds();
    wait(|| monitor.played_seconds() > played);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert_eq!(control.current_generation(), generation);
    assert_eq!(resources.clock.sample_rate(), sample_rate);
    assert!(resources.clock.output_latency_frames() > 0);
    // Manual mode takes exclusive ownership; stale PHASE and CoreAudio callbacks
    // must neither consume PCM nor advance the clock after retirement.
    wait(|| {
        owner
            .set_mode(AudioOutputMode::Manual, &config)
            .unwrap()
            .is_some()
    });
    let paused = stopped_clock(&owner, &resources.clock);
    let callback_storage = Arc::downgrade(&owner.consumer);
    drop(owner);
    wait(|| callback_storage.upgrade().is_none());
    assert_eq!(resources.clock.current_samples(), paused);
    eprintln!(
        "PHASE recovery acceptance: rate={sample_rate}, clock={paused}, injected_interruption=true, injected_routes=2, injected_media_reset=true, injected_callback_failure=true, explicit_coreaudio_fallback=true, single_clock=true, stopped=true, diagnostics={:?}",
        diagnostics.snapshot()
    );
}
