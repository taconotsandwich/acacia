use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::clock::beat_clock::BeatClock;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::command_capture::RecordedTransition;
use acacia_audio_device::state::play::transition::AudioStateInternal as _;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::clock::ScheduledTime;
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;
use acacia_audio_mixer::command::transition::ActiveVoiceInternal;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::TransitionProgress;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::modulation::Modulator;
use acacia_audio_mixer::voice::modulation::ModulatorSource;
use acacia_audio_mixer::voice::preset::AudioPreset;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;
use acacia_audio_mixer::{
    command::{VoiceTransition, transition::TransitionBridge},
    mixer::state::ActiveVoice,
    voice::group::GroupStart,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) fn prepared(id: u32, value: f32, at: u64) -> ActiveVoice {
    ActiveVoice::from_prepared(
        AudioCommand::PlayVoice {
            voice_id: VoiceId(id),
            source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
            clip_data: vec![value; 1024].into(),
            clip_sample_rate: 48000,
            clip_channels: 1,
            start: VoiceStart {
                start_at: Some(at.into()),
                looping: true,
                ..Default::default()
            },
        },
        48000,
    )
    .unwrap()
}

pub(super) fn waiting(
    old: VoiceId,
    at: u64,
    overlap: bool,
    policy: TransitionLatePolicy,
) -> (
    Box<VoiceTransition>,
    Arc<AtomicBool>,
    Arc<TransitionProgress>,
) {
    let ready = Arc::new(AtomicBool::new(false));
    let start = Arc::new(
        GroupStart::new(
            vec![
                acacia_audio_mixer::voice::stream::manual::PrimingSignal::new(
                    Arc::clone(&ready),
                    None,
                ),
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    let progress = Arc::new(
        TransitionProgress::new(
            Arc::clone(&start),
            at,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    (
        Box::new(VoiceTransition {
            _storage: VoiceTransition::reserve(1, 1, &acacia_audio_core::AudioMemory::default())
                .unwrap(),
            voices: vec![Some(prepared(90, 0.75, at))].into_boxed_slice(),
            old: Box::new([old]),
            start,
            progress: Arc::clone(&progress),
            at,
            fade_at: None,
            fade_ready: false,
            fade: Fade::linear(8.0 / 48000.0),
            late_policy: policy,
            overlap,
            bridge: None,
            rate: 48000,
            stopping: false,
        }),
        ready,
        progress,
    )
}

pub(super) fn old_voice(run: &mut Run) -> VoiceId {
    let source = AudioClip::buffered(vec![0.25; 1024].into(), 48000, 1, 1024, 1024.0 / 48000.0);
    run.audio
        .play(
            &source,
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap()
}

fn recorded(log: &AudioCommandCaptureLog) -> &RecordedTransition {
    log.commands
        .iter()
        .find_map(|record| match &record.command {
            RecordedAudioCommand::Transition { transition } => Some(transition.as_ref()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn command_capture_replay_preserves_prepared_transition_effects_modulation_fades_and_stretch() {
    for overlap in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        run.render(31);
        let next = clip();
        let options = PlayOptions {
            start_at: Some(80.into()),
            start_seconds: 0.001,
            looping: true,
            fade_in: Fade::s_curve(13.7 / 48000.0),
            volume: 0.35,
            pan: 0.3,
            playback_rate: 1.2,
            time_stretch: TimeStretchOptions {
                tempo: 0.8,
                transpose_semitones: 1.5,
                quality: TimeStretchQuality::LowLatency,
            },
            preset: Some(AudioPreset {
                effects: vec![
                    DspEffectConfig::Tremolo {
                        rate_hz: 5.0,
                        depth: 0.5,
                    }
                    .into(),
                ],
                modulators: vec![Some(Modulator::volume(ModulatorSource::Random {
                    seed: 529,
                    rate_hz: 30.0,
                    min: 0.4,
                    max: 1.0,
                }))],
                ..Default::default()
            }),
            ..Default::default()
        };
        let (voices, _) = run
            .audio
            .transition_event_group(
                &[old],
                &[(&next, options)],
                false,
                false,
                Fade::ease_out(24.3 / 48000.0),
                acacia_audio_mixer::command::DuckingRamp {
                    initial: 0.8,
                    target: 0.4,
                    fade: Fade::linear(39.3 / 48000.0),
                    dsp_sample: 31,
                },
                TransitionLatePolicy::WaitForReady,
                overlap,
                None,
            )
            .unwrap();
        run.render(200);
        run.audio
            .set_volume(voices[0], 0.6, Fade::linear(0.005))
            .unwrap();
        run.render(4096);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(recorded(&log).voices[0].fade.duration, 13);
        assert!(recorded(&log).fade_commit.first_true.is_some());
        let expected = std::mem::take(&mut run.samples);
        drop(run);
        drop(next);
        assert_eq!(replay(log, &[7, 211, 3]), expected);
    }
}

#[test]
fn command_capture_replay_observes_late_transition_readiness_even_when_the_clock_stalls() {
    for policy in [
        TransitionLatePolicy::WaitForReady,
        TransitionLatePolicy::KeepDeadline,
    ] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        let (transition, ready, _) = waiting(old, 0, false, policy);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        for _ in 0..3 {
            run.render(17);
            run.mixer.clock.set_replay_sample(0);
        }
        ready.store(true, Ordering::Release);
        run.render(57);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert!(recorded(&log).readiness.first_true.unwrap() > 0);
        assert_eq!(replay(log, &[13, 29]), run.samples);
    }
}

#[test]
fn command_capture_replay_cancels_queued_and_waiting_transitions_without_stopping_sources() {
    for installed in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        let (transition, _, progress) =
            waiting(old, 300, false, TransitionLatePolicy::WaitForReady);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        if installed {
            run.render(31);
        }
        assert!(progress.try_cancel());
        run.render(151);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert!(recorded(&log).cancellation.first_true.is_some());
        assert!(run.samples.iter().all(|sample| *sample > 0.0));
        assert_eq!(replay(log, &[9, 73]), run.samples);
    }
}

#[test]
fn command_capture_replay_keeps_transition_instrument_readiness_and_pauses_independent() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let (mut transition, ready, _) = waiting(old, 11, true, TransitionLatePolicy::WaitForReady);
    let instrument_ready = Arc::new(AtomicBool::new(false));
    let instrument = Arc::new(
        GroupStart::new(
            vec![
                acacia_audio_mixer::voice::stream::manual::PrimingSignal::new(
                    Arc::clone(&instrument_ready),
                    None,
                ),
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    transition._storage = VoiceTransition::reserve(2, 2, &run.audio.memory()).unwrap();
    transition.voices =
        vec![Some(prepared(90, 0.75, 11)), Some(prepared(91, 0.5, 11))].into_boxed_slice();
    transition.old = vec![old, VoiceId(91)].into_boxed_slice();
    transition.bridge = Some(TransitionBridge {
        slot: 1,
        voice: VoiceId(91),
        start: instrument,
        remaining: 47,
        last_sample: None,
        running: false,
        fading: false,
    });
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(17);
    instrument_ready.store(true, Ordering::Release);
    ready.store(true, Ordering::Release);
    run.render(23);
    run.audio
        .try_send(AudioCommand::PauseVoice {
            voice_id: VoiceId(90),
        })
        .unwrap();
    run.render(71);
    run.audio
        .try_send(AudioCommand::ResumeVoice {
            voice_id: VoiceId(90),
        })
        .unwrap();
    run.render(193);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(
        recorded(&log)
            .bridge
            .as_ref()
            .unwrap()
            .readiness
            .first_true
            .is_some()
    );
    assert_eq!(replay(log, &[1, 37, 93]), run.samples);
}

#[test]
fn command_capture_replay_preserves_rejected_transition_source_stops() {
    for overlap in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        run.render(16);
        let (mut transition, _, _) = waiting(old, 16, overlap, TransitionLatePolicy::WaitForReady);
        transition.rate = 44100;
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(16);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.rejected, 1);
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(
            run.samples[32..].iter().all(|sample| *sample == 0.0),
            !overlap
        );
        assert_eq!(replay(log, &[11]), run.samples);
    }
}

#[test]
fn command_capture_transition_decisions_preserve_cancellation_between_check_and_fade() {
    let gate =
        Arc::new(GroupStart::new(Vec::new(), &acacia_audio_core::AudioMemory::default()).unwrap());
    let original = TransitionProgress::new(
        Arc::clone(&gate),
        100,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    original.cancellation.enable();
    original.fade_commit.enable();
    assert!(!original.cancellation_won());
    assert!(original.try_cancel());
    assert!(!original.commit_fade(90, 100));
    assert!(original.cancellation_won());
    let failed = acacia_audio_mixer::command_capture::graph_replay::ReplayFailure::new(
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let replay = TransitionProgress::replay(
        gate,
        100,
        original.cancellation.recorded(),
        original.fade_commit.recorded(),
        Arc::clone(&failed),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(!replay.cancellation_won());
        assert!(!replay.commit_fade(90, 100));
        assert!(replay.cancellation_won());
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(!failed.value.load(Ordering::Relaxed));
}

#[test]
fn command_capture_transition_replay_rejects_missing_or_reversed_runtime_observations() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let (transition, ready, _) = waiting(old, 0, false, TransitionLatePolicy::WaitForReady);
    ready.store(true, Ordering::Release);
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(64);
    capture.stop();
    let log = capture.snapshot();
    let mut broken = log.clone();
    let RecordedAudioCommand::Transition { transition } = &mut broken.commands[1].command else {
        panic!("transition")
    };
    transition.readiness.reversed = true;
    assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut broken = log;
    let RecordedAudioCommand::Transition { transition } = &mut broken.commands[1].command else {
        panic!("transition")
    };
    transition.readiness = Default::default();
    let mut replay =
        AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.render(&mut [0.0; 128]).is_err());
    assert!(replay.render(&mut [0.0; 128]).is_err());
    let trace = acacia_audio_mixer::command_capture::decision::DecisionTrace::default();
    trace.enable();
    assert!(trace.query(|| true));
    assert!(!trace.query(|| false));
    assert!(trace.recorded().validate().is_err());
}

#[test]
fn command_capture_replay_retimes_paused_released_transition_voices() {
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let at = clock.schedule_beat(&run.audio, 0.01).unwrap();
    let source = clip();
    let options = PlayOptions {
        looping: true,
        start_at: Some(at),
        ..Default::default()
    };
    let (voices, _) = run
        .audio
        .transition_event_group(
            &[old],
            &[(&source, options)],
            true,
            true,
            Fade::linear(8.0 / 48000.0),
            Default::default(),
            TransitionLatePolicy::WaitForReady,
            false,
            None,
        )
        .unwrap();
    run.render(40);
    clock.set_bpm(60.0).unwrap();
    run.render(600);
    run.audio.resume(voices[0]).unwrap();
    run.render(1000);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(
        recorded(&log).voices[0].state,
        acacia_audio_mixer::voice::source::VoiceState::Paused
    );
    assert!(recorded(&log).voices[0].playback.start.key_off);
    assert_eq!(replay(log, &[23, 111]), run.samples);
}

#[test]
fn command_capture_replay_supersedes_pending_transition_without_replacing_its_original_source() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let source = clip();
    let options = |at| PlayOptions {
        start_at: Some(ScheduledTime::from(at)),
        looping: true,
        ..Default::default()
    };
    let (first, _) = run
        .audio
        .transition_event_group(
            &[old],
            &[(&source, options(300))],
            false,
            false,
            Fade::linear(0.001),
            Default::default(),
            TransitionLatePolicy::WaitForReady,
            false,
            None,
        )
        .unwrap();
    run.render(80);
    run.audio
        .transition_event_group(
            &first,
            &[(&source, options(700))],
            false,
            false,
            Fade::linear(0.001),
            Default::default(),
            TransitionLatePolicy::WaitForReady,
            false,
            None,
        )
        .unwrap();
    run.render(1000);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples[600..1200].iter().all(|sample| *sample > 0.0));
    assert_eq!(replay(log, &[5, 79]), run.samples);
}

#[test]
fn command_capture_replay_handles_empty_buffered_transition_destinations() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = AudioClip::buffered(Arc::from([]), 48000, 1, 0, 0.0);
    run.audio.play(&source, &PlayOptions::default()).unwrap();
    let old = old_voice(&mut run);
    run.render(17);
    run.audio
        .transition_event_group(
            &[old],
            &[(&source, PlayOptions::default())],
            false,
            false,
            Fade::linear(8.0 / 48000.0),
            Default::default(),
            TransitionLatePolicy::WaitForReady,
            false,
            None,
        )
        .unwrap();
    run.render(97);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples[100..].iter().all(|sample| *sample == 0.0));
    assert_eq!(replay(log, &[11]), run.samples);
}

#[test]
fn command_capture_transition_outcomes_after_capture_stop_do_not_change_the_recorded_prefix() {
    for cancelled in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        let (transition, ready, progress) =
            waiting(old, 0, false, TransitionLatePolicy::WaitForReady);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(64);
        capture.stop();
        let waiting = capture.snapshot();
        let expected = run.samples.clone();
        if cancelled {
            assert!(progress.try_cancel());
        } else {
            ready.store(true, Ordering::Release);
        }
        run.render(129);
        let settled = capture.snapshot();
        assert_eq!(waiting.render_blocks, settled.render_blocks);
        assert_eq!(replay(waiting, &[17]), expected);
        assert_eq!(replay(settled, &[13]), expected);
    }
}
