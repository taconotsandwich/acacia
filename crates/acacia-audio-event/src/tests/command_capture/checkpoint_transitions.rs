use super::*;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedTransition;
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;
use acacia_audio_mixer::command::transition::TransitionBridge;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::TransitionPhase;
use acacia_audio_voice::voice::group::GroupStart;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn saved(log: &AudioCommandCaptureLog) -> &RecordedTransition {
    let state = log.checkpoint.as_ref().unwrap();
    assert_eq!(state.transitions.iter().flatten().count(), 1);
    state.transitions.iter().flatten().next().unwrap()
}

#[test]
fn command_capture_checkpoint_resumes_waiting_transitions_across_recordings() {
    for policy in [
        TransitionLatePolicy::WaitForReady,
        TransitionLatePolicy::KeepDeadline,
    ] {
        let mut run = Run::new();
        let old = transitions::old_voice(&mut run);
        let (transition, ready, _) = transitions::waiting(old, 80, false, policy);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(31);
        for prime in [false, false, true] {
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(17);
            if prime {
                ready.store(true, Ordering::Release);
            }
            run.render(101);
            capture.stop();
            let log = capture.snapshot();
            assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
            assert!(saved(&log).readiness.queries > 0);
            assert_eq!(replay(log, &[7, 61, 3]), run.samples);
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_partly_rendered_transition_fades() {
    for shape in [
        FadeShape::Linear,
        FadeShape::SCurve,
        FadeShape::EaseIn,
        FadeShape::EaseOut,
    ] {
        let mut run = Run::new();
        let old = transitions::old_voice(&mut run);
        let (mut transition, ready, _) =
            transitions::waiting(old, 100, false, TransitionLatePolicy::WaitForReady);
        transition.fade = Fade {
            seconds: 80.5 / 48000.0,
            shape,
        };
        ready.store(true, Ordering::Release);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(43);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(173);
        let log = checkpoint::finish(run, capture);
        let state = saved(&log).checkpoint.unwrap();
        assert_eq!(state.fade_at, None);
        assert_eq!(state.progress.phase, TransitionPhase::Fading as u8);
    }
}

#[test]
fn command_capture_checkpoint_retains_bridge_progress_and_shared_gates() {
    for start_bridge in [false, true] {
        let mut run = Run::new();
        let old = transitions::old_voice(&mut run);
        let (mut transition, ready, _) =
            transitions::waiting(old, 11, true, TransitionLatePolicy::KeepDeadline);
        let bridge_ready = Arc::new(AtomicBool::new(start_bridge));
        let gate = Arc::new(
            GroupStart::new(
                vec![
                    acacia_audio_voice::voice::stream::manual::PrimingSignal::new(
                        Arc::clone(&bridge_ready),
                        None,
                    ),
                ],
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        );
        transition._storage =
            acacia_audio_mixer::command::VoiceTransition::reserve(2, 2, &run.audio.memory())
                .unwrap();
        transition.voices = vec![
            Some(transitions::prepared(90, 0.75, 11)),
            Some(transitions::prepared(91, 0.5, 11)),
        ]
        .into_boxed_slice();
        transition.old = vec![old, VoiceId(91)].into_boxed_slice();
        transition.bridge = Some(TransitionBridge {
            slot: 1,
            voice: VoiceId(91),
            start: gate,
            remaining: 47,
            last_sample: None,
            running: false,
            fading: false,
        });
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(29);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.audio
            .try_send(AudioCommand::PauseVoice {
                voice_id: VoiceId(90),
            })
            .unwrap();
        bridge_ready.store(true, Ordering::Release);
        run.render(71);
        run.audio
            .try_send(AudioCommand::ResumeVoice {
                voice_id: VoiceId(90),
            })
            .unwrap();
        run.render(29);
        ready.store(true, Ordering::Release);
        run.render(193);
        let log = checkpoint::finish(run, capture);
        let bridge = saved(&log).checkpoint.unwrap().bridge.unwrap();
        assert_eq!(bridge.last_sample.is_some(), start_bridge);
        if start_bridge {
            assert!(
                log.checkpoint
                    .as_ref()
                    .unwrap()
                    .active
                    .iter()
                    .flatten()
                    .any(|voice| {
                        voice.voice.playback.voice_id == VoiceId(91)
                            && voice.group_start == Some(bridge.start)
                    })
            );
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_transition_cancellation_and_stopping() {
    for mode in 0..4 {
        let mut run = Run::new();
        let old = transitions::old_voice(&mut run);
        let (transition, _, progress) =
            transitions::waiting(old, 300, false, TransitionLatePolicy::WaitForReady);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(31);
        if mode == 0 {
            assert!(progress.try_cancel());
        }
        if mode == 3 {
            run.audio.stop(VoiceId(90), Fade::linear(0.005)).unwrap();
            run.render(19);
        }
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(17);
        match mode {
            1 => assert!(progress.try_cancel()),
            2 => run.audio.stop(VoiceId(90), Fade::linear(0.005)).unwrap(),
            _ => (),
        }
        run.render(301);
        checkpoint::finish(run, capture);
    }
}

#[test]
fn command_capture_checkpoint_rejects_invalid_pending_transition_state() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let (transition, ready, _) =
        transitions::waiting(old, 80, false, TransitionLatePolicy::WaitForReady);
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(31);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(17);
    ready.store(true, Ordering::Release);
    run.render(101);
    let log = checkpoint::finish(run, capture);
    for fault in 0..5 {
        let mut broken = log.clone();
        let state = broken.checkpoint.as_mut().unwrap();
        let transition = state.transitions.iter_mut().flatten().next().unwrap();
        match fault {
            0 => transition.checkpoint = None,
            1 => transition.checkpoint.as_mut().unwrap().start = u64::MAX,
            2 => transition.checkpoint.as_mut().unwrap().progress.phase = 255,
            3 => transition.voices[0].playback.voice_id = old,
            _ => transition.readiness.first_true = Some(u64::MAX),
        }
        assert!(
            AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_checkpoint_keeps_ready_decisions_relative_to_each_capture() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let (transition, ready, _) =
        transitions::waiting(old, 1000, false, TransitionLatePolicy::WaitForReady);
    ready.store(true, Ordering::Release);
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(31);
    for _ in 0..3 {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(17);
        run.render(31);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(saved(&log).readiness.first_true, Some(0));
        assert_eq!(replay(log, &[7]), run.samples);
    }
}

#[test]
fn command_capture_checkpoint_preserves_vacant_transition_slots() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let (first, _, cancel) =
        transitions::waiting(old, 300, false, TransitionLatePolicy::WaitForReady);
    let (mut second, ready, _) =
        transitions::waiting(old, 100, false, TransitionLatePolicy::WaitForReady);
    second.voices[0].as_mut().unwrap().id = VoiceId(91);
    run.audio
        .try_send(AudioCommand::TransitionGroup(first))
        .unwrap();
    run.audio
        .try_send(AudioCommand::TransitionGroup(second))
        .unwrap();
    run.render(31);
    assert!(cancel.try_cancel());
    run.render(17);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    ready.store(true, Ordering::Release);
    run.render(173);
    let log = checkpoint::finish(run, capture);
    let state = log.checkpoint.unwrap();
    assert!(state.transitions[0].is_none());
    assert!(state.transitions[1].is_some());
}
