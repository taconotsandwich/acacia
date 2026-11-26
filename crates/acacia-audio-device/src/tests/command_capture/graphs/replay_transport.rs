use super::*;

#[test]
fn command_capture_replay_keeps_grouped_graph_inputs_waiting_for_the_group() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(0.5, "gain", 4);
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    let mut control = renderer.control.take().unwrap();
    control
        .send("gain", Some(GraphValue::Float(0.25)), 2)
        .unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(
        acacia_audio_voice::voice::group::GroupStart::new(
            vec![
                acacia_audio_voice::voice::stream::manual::PrimingSignal::new(
                    Arc::clone(&ready),
                    None,
                ),
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                _storage: acacia_audio_mixer::command::VoiceGroup::reserve(1, &run.audio.memory())
                    .unwrap(),
                commands: vec![Some(AudioCommand::PlaySourceGraph {
                    voice_id: VoiceId(91),
                    start: VoiceStart::default(),
                    graph: acacia_audio_source_graph::runtime::replacement::GraphVoice::new(
                        renderer,
                    )
                    .unwrap(),
                })]
                .into_boxed_slice(),
                start: gate,
            },
        ))
        .unwrap();
    run.render(64);
    assert_eq!(capture.snapshot().status.queued_graph_inputs, 1);
    ready.store(true, Ordering::Release);
    run.render(37);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let at = log.graph_inputs[0].application.unwrap();
    assert_eq!((at.sample_index, at.dsp_sample), (0, 64));
    assert!(run.samples[..128].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[128..].iter().all(|sample| *sample > 0.0));
    assert_eq!(replay(log, &[11, 29]), run.samples);
}

#[test]
fn command_capture_replay_uses_actual_graph_pcm_length_including_empty_clips() {
    for samples in [Vec::new(), vec![0.25; 32]] {
        let mut definition = SourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "clip".into(),
                    channels: 1,
                    looping: false,
                    autoplay: true,
                },
            )
            .output("audio", GraphPin::new(1, "audio"))
            .output("finished", GraphPin::new(1, "finished"));
        // Buffered nodes use resident PCM length; advisory frame metadata may
        // be unknown. Replay must not introduce a stricter source contract.
        let clip = Arc::new(AudioClip::buffered(samples.into(), 48000, 1, 0, 0.0));
        let source = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48000,
                SourceGraphOptions {
                    tail_seconds: 0.0,
                    ..Default::default()
                },
                |_| Some(Arc::clone(&clip)),
            )
            .unwrap();
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.audio.play(&source, &PlayOptions::default()).unwrap();
        run.render(64);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(replay(log, &[7]), run.samples);
    }
}

#[test]
fn command_capture_stop_keeps_graph_inputs_in_an_already_captured_callback() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run
        .audio
        .play(&graph(0.5, "gain", 4), &PlayOptions::default())
        .unwrap();
    run.render(8);
    let mut block = capture.snapshot().render_blocks[0];
    block.render_block = 1;
    block.render_frame = 8;
    block.dsp_sample = 8;
    // Reserve the second callback explicitly to stop between its admission
    // and the graph's input polling, without a thread-scheduling race.
    let ticket = capture.inner.shared.timeline.claim().unwrap();
    capture.stop();
    assert!(run.audio.capture_commands(Default::default()).is_err());
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.25), 8)
        .unwrap();
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 1);
    assert_eq!(capture.snapshot().status.pending_render_blocks, 1);
    run.render(8);
    capture.inner.shared.timeline.finish(ticket, block);
    let log = capture.snapshot();
    assert_eq!(log.status.pending_render_blocks, 0);
    assert_eq!(log.status.applied_graph_inputs, 1);
    assert_eq!(replay(log, &[5]), run.samples);
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(1.0), 16)
        .unwrap();
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 1);
    let next = run.audio.capture_commands(Default::default()).unwrap();
    capture.stop();
    assert!(next.snapshot().status.recording);
}
