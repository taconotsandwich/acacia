use acacia_audio_device::clock::beat_clock::BeatClock;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::stream::streaming_voice_with_latency;

use super::*;
use acacia_audio_mixer::clock::deadline::ScheduledTimeInternal;
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;
use acacia_audio_mixer::command::transition::ActiveVoiceInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_mixer::{
    mixer::state::ActiveVoice, source_graph::runtime::replacement::GraphVoice,
};
use std::sync::{Arc, atomic::Ordering};

#[test]
fn command_capture_checkpoint_retimes_and_freezes_shared_transition_deadlines() {
    let mut run = Run::new();
    let mut clock = BeatClock::new(run.audio.clock_handle());
    let start = clock.schedule_beat(&run.audio, 0.01).unwrap();
    let old = transitions::old_voice(&mut run);
    let (mut transition, ready, _) =
        transitions::waiting(old, 320, false, TransitionLatePolicy::WaitForReady);
    transition._storage =
        acacia_audio_mixer::command::VoiceTransition::reserve(2, 1, &run.audio.memory()).unwrap();
    transition.voices = vec![
        Some(transitions::prepared(90, 0.5, 320)),
        Some(transitions::prepared(91, 0.7, 320)),
    ]
    .into_boxed_slice();
    transition.voices[0].as_mut().unwrap().start_at = Some(start.offset_frames(30));
    transition.voices[1].as_mut().unwrap().start_at = Some(start.offset_frames(80));
    transition.fade = Fade::linear(40.5 / 48000.0);
    ready.store(true, Ordering::Release);
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.audio
        .play(
            &clip(),
            &PlayOptions {
                start_at: Some(start.offset_frames(400)),
                looping: true,
                volume: 0.1,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(31);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    clock.set_bpm(60.0).unwrap();
    run.render(500);
    // The edit preserves the first 31 samples of musical progress.
    assert_eq!(start.dsp_sample(), 449);
    clock.set_bpm(240.0).unwrap();
    run.render(601);
    assert_eq!(start.dsp_sample(), 449);
    checkpoint::finish(run, capture);
}

#[test]
fn command_capture_checkpoint_replays_pending_streams_and_release_pcm() {
    for overlap in [false, true] {
        let mut run = Run::new();
        let old = transitions::old_voice(&mut run);
        let (mut producer, stream) = streaming_voice_with_latency(24000, 1, 120).unwrap();
        let (mut tail, release) = streaming_voice_with_latency(24000, 1, 120).unwrap();
        let mut transition = transition_streams::transition(
            old,
            stream,
            Some(release),
            VoiceStart {
                looping: true,
                loop_region: Some(100..500),
                start_frame: 100,
                ..Default::default()
            },
        );
        transition.overlap = overlap;
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(31);
        for prime in [false, true] {
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(17);
            if prime {
                producer.write_interleaved(&streams::pcm(900, 1));
                producer.prime();
                tail.write_interleaved(&vec![-0.3; 700]);
                tail.finish();
            }
            run.render(251);
            if prime {
                run.audio.key_off(VoiceId(90)).unwrap();
                run.render(2101);
            }
            capture.stop();
            let log = capture.snapshot();
            assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
            assert_eq!(replay(log, &[7, 131]), run.samples);
        }
    }
}

#[test]
fn command_capture_checkpoint_restores_pending_graph_history_and_assets() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let source = checkpoint_graphs::source(
        SourceGraphNodeKind::Clip {
            clip: "tone".into(),
            channels: 1,
            looping: true,
            autoplay: true,
        },
        1,
        &Arc::new(clip()),
    );
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    renderer.control.take();
    let mut graph = GraphVoice::new(renderer).unwrap();
    for at in 0..131 {
        graph.sample(at, 0.7);
    }
    let (mut transition, ready, _) =
        transitions::waiting(old, 80, false, TransitionLatePolicy::WaitForReady);
    transition.voices[0] = Some(
        ActiveVoice::from_prepared(
            AudioCommand::PlaySourceGraph {
                voice_id: VoiceId(90),
                graph,
                start: VoiceStart {
                    start_at: Some(80.into()),
                    ..Default::default()
                },
            },
            48000,
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(31);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(17);
    ready.store(true, Ordering::Release);
    run.render(709);
    drop(source);
    let log = checkpoint::finish(run, capture);
    let transition = log
        .checkpoint
        .as_ref()
        .unwrap()
        .transitions
        .iter()
        .flatten()
        .next()
        .unwrap();
    let RecordedSource::Graph { graph, .. } = &transition.voices[0].playback.source else {
        panic!()
    };
    assert!(
        graph
            .history
            .as_ref()
            .is_some_and(|bytes| !bytes.is_empty())
    );
}

#[test]
fn command_capture_checkpoint_retains_pending_assets_and_charges_the_budget() {
    let mut run = Run::new();
    let old = transitions::old_voice(&mut run);
    let (mut transition, ready, _) =
        transitions::waiting(old, 80, false, TransitionLatePolicy::WaitForReady);
    let samples: Arc<[f32]> = vec![0.3; 48000].into();
    let weak = Arc::downgrade(&samples);
    transition.voices[0].as_mut().unwrap().sample_source =
        acacia_audio_mixer::mixer::state::VoiceSampleSource::Buffer(samples);
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition))
        .unwrap();
    run.render(31);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 65536,
            ..Default::default()
        })
        .unwrap();
    run.render(17);
    capture.stop();
    assert_eq!(
        capture.snapshot().status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
    drop(capture);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    ready.store(true, Ordering::Release);
    run.render(113);
    capture.stop();
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    assert!(weak.upgrade().is_some());
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(log.status.checkpoint_bytes >= 48000 * 4);
    drop(capture);
    assert!(weak.upgrade().is_none());
    assert_eq!(replay(log, &[37]), expected);
}

#[test]
fn command_capture_checkpoint_preserves_superseding_transitions_and_capacity_rejection() {
    for overlap in [false, true] {
        let mut run = Run::configured(AudioConfig {
            buffer_size: 64,
            physical_voices: 2,
            virtual_voices: 2,
            ..Default::default()
        });
        let old = transitions::old_voice(&mut run);
        let (transition, _, _) =
            transitions::waiting(old, 80, overlap, TransitionLatePolicy::WaitForReady);
        run.audio
            .try_send(AudioCommand::TransitionGroup(transition))
            .unwrap();
        run.render(31);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(17);
        let (mut rejected, _, _) =
            transitions::waiting(old, 200, overlap, TransitionLatePolicy::WaitForReady);
        rejected._storage =
            acacia_audio_mixer::command::VoiceTransition::reserve(2, 1, &run.audio.memory())
                .unwrap();
        rejected.voices = vec![
            Some(transitions::prepared(94, 0.4, 200)),
            Some(transitions::prepared(95, 0.6, 200)),
        ]
        .into_boxed_slice();
        run.audio
            .try_send(AudioCommand::TransitionGroup(rejected))
            .unwrap();
        run.render(13);
        assert_eq!(
            run.mixer.checkpoint_transitions().iter().flatten().count(),
            1
        );
        assert!(
            run.mixer
                .checkpoint_transitions()
                .iter()
                .flatten()
                .next()
                .unwrap()
                .contains(VoiceId(90))
        );
        assert_eq!(run.mixer.active_voices.get(&old).is_some(), overlap);
        let (mut next, ready, _) = transitions::waiting(
            VoiceId(90),
            100,
            overlap,
            TransitionLatePolicy::WaitForReady,
        );
        next.voices[0].as_mut().unwrap().id = VoiceId(92);
        ready.store(true, Ordering::Release);
        run.audio
            .try_send(AudioCommand::TransitionGroup(next))
            .unwrap();
        run.render(173);
        checkpoint::finish(run, capture);
    }
}
