use super::*;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::RecordedGroupCheckpoint;
use acacia_audio_mixer::command_capture::RecordedGroupGate;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::voice::group::GroupStart;
use acacia_audio_mixer::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_mixer::voice::stream::streaming_voice_with_latency;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn saved(log: &AudioCommandCaptureLog) -> RecordedGroupCheckpoint {
    let state = log.checkpoint.as_ref().unwrap();
    assert_eq!(state.groups.len(), 1);
    let group = state.groups[0];
    assert!(
        state
            .active
            .iter()
            .chain(&state.scheduled)
            .flatten()
            .all(|voice| voice.group_start == Some(group.id))
    );
    group
}

#[test]
fn command_capture_checkpoint_preserves_already_started_groups_before_new_stops() {
    let mut run = Run::new();
    let (_, ready) = groups::group(&run);
    ready.store(true, Ordering::Release);
    run.render(131);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    // Stopping a member of an already-started group must not cancel its peer.
    run.audio
        .try_send(AudioCommand::StopVoice {
            voice_id: VoiceId(40),
            fade: Fade::linear(0.001),
        })
        .unwrap();
    run.render(73);
    run.render(131);
    assert!(run.samples[146..].iter().any(|value| value.abs() > 0.01));
    let log = checkpoint::finish(run, capture);
    let group = saved(&log);
    assert_eq!(
        group.initial,
        RecordedGroupGate::Started {
            dsp_sample: 0,
            render_frame: 0
        }
    );
    assert_eq!(group.outcome, group.initial);
}

#[test]
fn command_capture_checkpoint_starts_waiting_groups_by_render_frame_when_clock_is_fixed() {
    let mut run = Run::new();
    let (_, ready) = groups::group(&run);
    run.render(37);
    run.mixer.clock.set_replay_sample(0);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    for _ in 0..2 {
        run.render(19);
        run.mixer.clock.set_replay_sample(0);
    }
    ready.store(true, Ordering::Release);
    run.render(113);
    assert!(run.samples[..76].iter().all(|value| *value == 0.0));
    assert!(run.samples[76..].iter().any(|value| value.abs() > 0.01));
    let log = checkpoint::finish(run, capture);
    let group = saved(&log);
    assert_eq!(group.initial, RecordedGroupGate::Waiting);
    assert_eq!(
        group.outcome,
        RecordedGroupGate::Started {
            dsp_sample: 0,
            render_frame: 75
        }
    );
}

#[test]
fn command_capture_checkpoint_preserves_group_cancellation_rejection_and_capacity() {
    for rejected in [false, true] {
        for before_capture in [false, true] {
            let mut run = Run::configured(AudioConfig {
                buffer_size: 64,
                physical_voices: 1,
                virtual_voices: 2,
                ..Default::default()
            });
            let (gate, _) = groups::group(&run);
            run.render(37);
            let cancel = || {
                if rejected {
                    gate.reject()
                } else {
                    gate.cancel()
                }
            };
            if before_capture {
                cancel();
            }
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.audio.try_send(groups::oscillator(90, 0.0)).unwrap();
            if !before_capture {
                run.render(13);
                cancel();
            }
            run.render(19);
            run.audio.try_send(groups::oscillator(91, 0.0)).unwrap();
            run.render(113);
            let log = checkpoint::finish(run, capture);
            let group = saved(&log);
            assert_eq!(
                group.initial,
                if before_capture {
                    if rejected {
                        RecordedGroupGate::Rejected { render_frame: None }
                    } else {
                        RecordedGroupGate::Cancelled { render_frame: None }
                    }
                } else {
                    RecordedGroupGate::Waiting
                }
            );
            let frame = Some(if before_capture { 37 } else { 50 });
            assert_eq!(
                group.outcome,
                if rejected {
                    RecordedGroupGate::Rejected {
                        render_frame: frame,
                    }
                } else {
                    RecordedGroupGate::Cancelled {
                        render_frame: frame,
                    }
                }
            );
        }
    }
}

#[test]
fn command_capture_checkpoint_keeps_scheduled_and_independent_group_gates_separate() {
    let mut run = Run::new();
    let mut signals = Vec::new();
    for group in 0..2 {
        let signal = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(
            GroupStart::new(
                vec![
                    acacia_audio_mixer::voice::stream::manual::PrimingSignal::new(
                        Arc::clone(&signal),
                        None,
                    ),
                ],
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        );
        let commands = (0..2)
            .map(|member| {
                let mut command = groups::oscillator(40 + group * 2 + member, group as f32 - 0.5);
                let AudioCommand::PlayOscillator { start, .. } = &mut command else {
                    unreachable!()
                };
                start.start_at = Some((83 + u64::from(member) * 44).into());
                Some(command)
            })
            .collect();
        run.audio
            .try_send(AudioCommand::PlayGroup(
                acacia_audio_mixer::command::VoiceGroup {
                    _storage: acacia_audio_mixer::command::VoiceGroup::reserve(
                        2,
                        &run.audio.memory(),
                    )
                    .unwrap(),
                    commands,
                    start: gate,
                },
            ))
            .unwrap();
        signals.push(signal);
    }
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.audio.set_paused(true).unwrap();
    signals[0].store(true, Ordering::Release);
    run.render(31);
    run.audio.set_paused(false).unwrap();
    run.render(101);
    signals[1].store(true, Ordering::Release);
    run.render(157);
    let log = checkpoint::finish(run, capture);
    let state = log.checkpoint.unwrap();
    assert_eq!(state.scheduled.iter().flatten().count(), 4);
    assert_eq!(state.groups.len(), 2);
    assert_ne!(state.groups[0].id, state.groups[1].id);
    assert_ne!(state.groups[0].outcome, state.groups[1].outcome);
}

#[test]
fn command_capture_checkpoint_retains_group_outcomes_after_stop_and_live_owner_drop() {
    let mut run = Run::new();
    let (gate, ready) = groups::group(&run);
    let weak = Arc::downgrade(&gate);
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    capture.stop();
    let waiting = capture.snapshot();
    let expected = std::mem::take(&mut run.samples);
    ready.store(true, Ordering::Release);
    run.render(73);
    drop(gate);
    drop(run);
    assert!(weak.upgrade().is_some());
    let settled = capture.snapshot();
    assert_eq!(saved(&waiting).outcome, RecordedGroupGate::Waiting);
    assert!(matches!(
        saved(&settled).outcome,
        RecordedGroupGate::Started {
            render_frame: 56,
            ..
        }
    ));
    assert_eq!(replay(waiting, &[13]), expected);
    assert_eq!(replay(settled, &[17]), expected);
    drop(capture);
    assert!(weak.upgrade().is_none());
}

#[test]
fn command_capture_checkpoint_preserves_unprimed_stream_group_members_across_captures() {
    let mut run = Run::new();
    let (mut producer, stream) = streaming_voice_with_latency(24000, 1, 120).unwrap();
    let gate = Arc::new(
        GroupStart::new(
            vec![stream.priming_signal()],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                _storage: acacia_audio_mixer::command::VoiceGroup::reserve(2, &run.audio.memory())
                    .unwrap(),
                commands: vec![
                    Some(groups::oscillator(40, -0.3)),
                    Some(streams::start(41, stream)),
                ]
                .into_boxed_slice(),
                start: Arc::clone(&gate),
            },
        ))
        .unwrap();
    run.render(17);
    for prime in [false, true] {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(19);
        if prime {
            producer.write_interleaved(&streams::pcm(1400, 1));
            producer.prime();
        }
        run.render(71);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(replay(log, &[1, 17, 113]), run.samples);
        drop(capture);
    }
}

#[test]
fn command_capture_checkpoint_rejects_missing_or_inconsistent_group_state() {
    let mut run = Run::new();
    let (_, ready) = groups::group(&run);
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    ready.store(true, Ordering::Release);
    run.render(73);
    let log = checkpoint::finish(run, capture);
    for fault in 0..8 {
        let mut broken = log.clone();
        let state = broken.checkpoint.as_mut().unwrap();
        match fault {
            0 => state.groups.clear(),
            1 => state.groups[0].id = 0,
            2 => state.groups.push(state.groups[0]),
            3 => {
                state
                    .active
                    .iter_mut()
                    .flatten()
                    .next()
                    .unwrap()
                    .group_start = Some(u64::MAX)
            }
            4 => {
                for voice in state.active.iter_mut().flatten() {
                    voice.group_start = None;
                }
            }
            5 => {
                state.groups[0].initial = RecordedGroupGate::Started {
                    dsp_sample: 0,
                    render_frame: 0,
                }
            }
            6 => {
                state.groups[0].outcome = RecordedGroupGate::Started {
                    dsp_sample: 0,
                    render_frame: 0,
                }
            }
            _ => {
                state.groups[0].outcome = RecordedGroupGate::Started {
                    dsp_sample: u64::MAX,
                    render_frame: 56,
                }
            }
        }
        assert!(
            AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}
