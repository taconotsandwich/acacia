use super::*;
use crate::command_capture::AudioCommandReplay;
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::GraphInputDisposition;
use acacia_audio_source_graph::engine::replacement::GraphVoice;
use acacia_audio_source_graph::engine::replacement::GraphVoiceInternal;

#[test]
fn command_capture_checkpoint_orders_graph_inputs_against_concurrent_capture_start() {
    for _ in 0..8 {
        let mut run = Run::new();
        let mut renderer = run.audio.prepare_graph(&graphs::graph(0.5, "gain", 256)).unwrap();
        let mut control = renderer.control.take().unwrap();
        run.audio
            .try_send(AudioCommand::PlaySourceGraph {
                voice_id: AudioVoiceId::from_raw(99),
                graph: GraphVoice::new(renderer).unwrap(),
                start: VoiceStart::default(),
            })
            .unwrap();
        run.render(7);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let capture = std::thread::scope(|scope| {
            let ready = std::sync::Arc::clone(&barrier);
            scope.spawn(move || {
                ready.wait();
                for index in 0..256 {
                    control
                        .send(
                            "gain",
                            Some(AudioGraphValue::Float(index as f32 / 257.0)),
                            30 + index / 4,
                        )
                        .unwrap();
                }
            });
            barrier.wait();
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(17);
            capture
        });
        run.render(127);
        checkpoint::finish(run, capture);
    }
}

#[test]
fn command_capture_graph_history_skips_recorded_controls_already_applied_before_submission() {
    let mut run = Run::new();
    let mut renderer = run.audio.prepare_graph(&graphs::graph(0.5, "gain", 4)).unwrap();
    let mut control = renderer.control.take().unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    control.send("gain", Some(AudioGraphValue::Float(0.3)), 1).unwrap();
    for at in 0..17 {
        renderer.sample(at, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    control.send("gain", Some(AudioGraphValue::Float(0.7)), 23).unwrap();
    run.audio
        .try_send(AudioCommand::PlaySourceGraph {
            voice_id: AudioVoiceId::from_raw(99),
            graph: GraphVoice::new(renderer).unwrap(),
            start: VoiceStart::default(),
        })
        .unwrap();
    run.render(37);
    let log = streams::finish(run, capture);
    assert_eq!(log.status.applied_graph_inputs, 2);
    assert_eq!(log.graph_inputs[0].application.unwrap().sample_index, 1);
    assert_eq!(log.graph_inputs[1].application.unwrap().sample_index, 40);
}

#[test]
fn command_capture_checkpoint_merges_existing_and_recorded_graph_controls_in_application_order() {
    for paused in [false, true] {
        for scheduled in [false, true] {
            let mut run = Run::new();
            let source = graphs::graph(0.5, "gain", 12);
            let voice = run
                .audio
                .play(
                    &source,
                    &AudioPlayOptions {
                        start_at: scheduled.then_some(100.into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            // This event is already in the renderer's sorted future queue.
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.7), 63)
                .unwrap();
            run.render(17);
            if paused {
                run.audio.pause(voice).unwrap();
                run.render(13);
            }
            // These remain in the producer ring when the checkpoint starts.
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.3), 59)
                .unwrap();
            run.audio.trigger_graph(voice, "play", 61).unwrap();
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            // This overlaps both the checkpoint and the recorded input log.
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.2), 63)
                .unwrap();
            run.render(7);
            // Earlier timestamps must interleave with the older queued events
            // when a paused or scheduled graph finally starts polling inputs.
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.9), 58)
                .unwrap();
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.8), 62)
                .unwrap();
            run.audio.trigger_graph(voice, "play", 60).unwrap();
            run.render(101);
            if paused {
                run.audio.resume(voice).unwrap();
            }
            run.render(19);
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.1), 1)
                .unwrap();
            run.render(23);
            assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
            let log = checkpoint::finish(run, capture);
            assert_eq!(log.status.applied_graph_inputs, 5);
            let last = log.graph_inputs.last().unwrap().application.unwrap();
            assert_eq!(last.order, 7);
        }
    }
}

#[test]
fn command_capture_checkpoint_keeps_full_control_queue_credits_and_prior_capture_receipts() {
    let mut run = Run::new();
    let source = graphs::graph(0.5, "gain", 2);
    let voice = run.audio.play(&source, &AudioPlayOptions::default()).unwrap();
    run.render(7);
    let first = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .set_graph_value(voice, "gain", AudioGraphValue::Float(0.7), 101)
        .unwrap();
    run.audio
        .set_graph_value(voice, "gain", AudioGraphValue::Float(0.3), 103)
        .unwrap();
    run.render(7);
    first.stop();
    // Drop the log while its queued events still own the old receipts.
    drop(first);
    for frames in [13, 111] {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(frames);
        if frames == 13 {
            assert!(matches!(
                run.audio.trigger_graph(voice, "play", 200),
                Err(AudioError::CommandQueueFull)
            ));
        } else {
            run.audio.trigger_graph(voice, "play", 140).unwrap();
            run.audio
                .set_graph_value(voice, "gain", AudioGraphValue::Float(0.9), 141)
                .unwrap();
            run.render(19);
        }
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(replay(log, &[1, 23]), run.samples);
    }
}

#[test]
fn command_capture_checkpoint_deduplicates_queued_and_discarded_controls() {
    for discard in [false, true] {
        let mut run = Run::new();
        let voice = run
            .audio
            .play(&graphs::graph(0.5, "gain", 4), &AudioPlayOptions::default())
            .unwrap();
        run.render(7);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.audio
            .set_graph_value(voice, "gain", AudioGraphValue::Float(0.0), 10000)
            .unwrap();
        run.render(19);
        if discard {
            run.audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
            run.render(240);
        }
        let log = checkpoint::finish(run, capture);
        assert_eq!(log.status.applied_graph_inputs, 0);
        assert_eq!(
            log.graph_inputs[0].disposition,
            if discard {
                GraphInputDisposition::Discarded
            } else {
                GraphInputDisposition::Queued
            }
        );
    }
}

#[test]
fn command_capture_replays_graph_commands_with_preexisting_pending_controls() {
    for processed in [false, true] {
        let mut run = Run::new();
        let source = graphs::graph(0.5, "gain", 8);
        let mut renderer = run.audio.prepare_graph(&source).unwrap();
        let mut control = renderer.control.take().unwrap();
        control.send("gain", Some(AudioGraphValue::Float(0.8)), 23).unwrap();
        if processed {
            for at in 0..11 {
                renderer.sample(at, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
            }
        }
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        control.send("gain", Some(AudioGraphValue::Float(0.3)), 23).unwrap();
        run.audio
            .try_send(AudioCommand::PlaySourceGraph {
                voice_id: AudioVoiceId::from_raw(99),
                graph: GraphVoice::new(renderer).unwrap(),
                start: VoiceStart::default(),
            })
            .unwrap();
        run.render(17);
        control.send("gain", Some(AudioGraphValue::Float(0.6)), 21).unwrap();
        run.render(37);
        let log = streams::finish(run, capture);
        assert_eq!(log.status.applied_graph_inputs, 2);
        assert_eq!(log.graph_inputs[0].application.unwrap().order, 2);
    }
}

#[test]
fn command_capture_rejects_conflicting_pending_input_identity_and_missing_order() {
    let mut run = Run::new();
    let voice = run
        .audio
        .play(&graphs::graph(0.5, "gain", 4), &AudioPlayOptions::default())
        .unwrap();
    run.render(7);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.audio
        .set_graph_value(voice, "gain", AudioGraphValue::Float(0.7), 23)
        .unwrap();
    run.audio
        .set_graph_value(voice, "gain", AudioGraphValue::Float(0.3), 29)
        .unwrap();
    run.render(37);
    let log = checkpoint::finish(run, capture);
    for field in ["id", "at", "input", "value", "duplicate"] {
        let mut altered = log.clone();
        match field {
            "id" => altered.graph_inputs[0].id = 0,
            "at" => altered.graph_inputs[0].at -= 1,
            "input" => altered.graph_inputs[0].input = usize::MAX,
            "value" => altered.graph_inputs[0].value = Some(AudioGraphValue::Float(0.9)),
            _ => altered.graph_inputs[1].id = altered.graph_inputs[0].id,
        }
        assert!(
            AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).is_err(),
            "{field}"
        );
    }
    let mut altered = log;
    altered.graph_inputs[1].application.as_mut().unwrap().order += 1;
    let mut replay = AudioCommandReplay::new(altered, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.render(&mut [0.0; 128]).is_err());
}
