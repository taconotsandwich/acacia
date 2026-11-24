use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioCodec;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::RecordedGraphClipSource;
use acacia_audio_mixer::voice::stream::{StreamingVoiceProducer, streaming_voice_with_latency};

use super::*;
use acacia_audio_mixer::source_graph::runtime::GraphRenderer;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphReplacementInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::{GraphReplacement, GraphVoice};
use std::sync::Arc;

fn renderer(rate: u32) -> (Box<GraphRenderer>, StreamingVoiceProducer) {
    let clip = Arc::new(AudioClip::streaming(
        Default::default(),
        AudioCodec::Wav,
        rate,
        1,
        16000,
        16000.0 / f64::from(rate),
    ));
    let source = checkpoint_graphs::source(
        SourceGraphNodeKind::Clip {
            clip: "tone".into(),
            channels: 1,
            looping: false,
            autoplay: true,
        },
        1,
        &clip,
    );
    let (mut producer, stream) = streaming_voice_with_latency(rate, 1, 120).unwrap();
    producer.write_interleaved(&streams::pcm(2600, 1));
    producer.prime();
    let mut stream = Some(stream);
    let mut renderer = source
        .0
        .instantiate_clips(
            &acacia_audio_core::AudioMemory::default(),
            &mut |_, clip, looping, autoplay| {
                acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip::with_source(
                    clip,
                    48000,
                    looping,
                    autoplay,
                    &acacia_audio_core::AudioMemory::default(),
                    || {
                        Ok(acacia_audio_mixer::mixer::state::VoiceSampleSource::Stream(
                            stream.take().unwrap().claim(),
                        ))
                    },
                )
                .map(|clip| {
                    clip as Box<dyn acacia_audio_mixer::source_graph::runtime::clip::GraphClip>
                })
            },
        )
        .unwrap();
    renderer.control.take();
    (renderer, producer)
}

#[test]
fn command_capture_checkpoint_preserves_both_streaming_graphs_across_repeated_captures() {
    for before in [79, 1103, 1697] {
        let mut run = Run::new();
        let (old, mut old_input) = renderer(24000);
        let (new, mut new_input) = renderer(32000);
        run.audio
            .try_send(AudioCommand::PlaySourceGraph {
                voice_id: VoiceId(71),
                graph: GraphVoice::new(old).unwrap(),
                start: VoiceStart::default(),
            })
            .unwrap();
        run.audio
            .try_send(AudioCommand::ReplaceSourceGraph {
                voice_id: VoiceId(71),
                replacement: GraphReplacement::new(new, 1000, Fade::ease_in(601.0 / 48000.0))
                    .unwrap(),
            })
            .unwrap();
        run.render(before);
        for _ in 0..3 {
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(17);
            old_input.flush_with_test_hook(|| run.render(3));
            old_input.write_interleaved(&streams::pcm(1400, 1));
            old_input.prime();
            new_input.flush_with_test_hook(|| run.render(3));
            new_input.write_interleaved(&streams::pcm(1400, 1));
            new_input.prime();
            run.render(41);
            capture.stop();
            let log = capture.snapshot();
            assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
            assert!(!log.stream_observations.is_empty());
            let voice = log
                .checkpoint
                .as_ref()
                .unwrap()
                .active
                .iter()
                .flatten()
                .next()
                .unwrap();
            let RecordedSource::Graph {
                graph,
                replacement: Some(replacement),
            } = &voice.voice.playback.source
            else {
                panic!("two recorded graphs")
            };
            assert_ne!(graph.id, replacement.graph.id);
            assert!(matches!(
                graph.clip_nodes[0].1,
                RecordedGraphClipSource::Stream { .. }
            ));
            assert!(matches!(
                replacement.graph.clip_nodes[0].1,
                RecordedGraphClipSource::Stream { .. }
            ));
            assert_eq!(replay(log, &[1, 19, 117]), run.samples);
            drop(capture);
        }
    }
}
