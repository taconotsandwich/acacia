use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::source_graph::GraphReplacementState;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::SourceGraph;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;

#[test]
fn wide_gain_mix_select_and_delay_keep_channel_values_and_exact_timing() {
    for channels in [12, 64] {
        let width = usize::from(channels);
        let source: Vec<_> = (0..8 * width).map(|index| index as f32 * 0.001).collect();
        let signal = GraphSignal::Audio { channels };
        let mut graph = SourceGraphDefinition::default();
        graph
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "source".into(),
                    channels,
                    looping: false,
                    autoplay: true,
                },
            )
            .node(
                2,
                SourceGraphNodeKind::Gain {
                    channels,
                    gain: 0.5,
                },
            )
            .node(
                3,
                SourceGraphNodeKind::Mix {
                    channels,
                    inputs: 2,
                },
            )
            .node(4, SourceGraphNodeKind::Delay { signal, frames: 3 })
            .node(5, SourceGraphNodeKind::Select { signal })
            .node(
                6,
                SourceGraphNodeKind::Constant {
                    value: GraphValue::Boolean(true),
                },
            )
            .connect(pin(1, "audio"), pin(2, "audio"))
            .connect(pin(1, "audio"), pin(3, "in_0"))
            .connect(pin(2, "audio"), pin(3, "in_1"))
            .connect(pin(3, "audio"), pin(4, "in"))
            .connect(pin(6, "out"), pin(5, "condition"))
            .connect(pin(4, "out"), pin(5, "a"))
            .connect(pin(1, "audio"), pin(5, "b"))
            .output("audio", pin(5, "out"));
        assert_eq!(graph.validate(None).unwrap().delay_samples, 3 * width);
        let graph = graph
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(16),
                |_| Some(clip(&source, channels)),
            )
            .unwrap();
        let (mut audio, mut mixer, rx) = engine_channels(channels);
        audio.play(&graph, &PlayOptions::default()).unwrap();
        let mut output = vec![0.0; 16 * width];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            for chunk in output.chunks_mut(5 * width) {
                let frames = chunk.len() / width;
                mixer.render(chunk, frames, width, 48_000);
                mixer.advance_clock(frames as u64);
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        for (index, actual) in output.iter().enumerate() {
            let expected = index
                .checked_sub(3 * width)
                .and_then(|index| source.get(index))
                .copied()
                .unwrap_or(0.0)
                * 1.5;
            assert!(
                (actual - expected).abs() < 1e-6,
                "{channels}/{index}: {actual} != {expected}"
            );
        }
    }
}

fn constant(channels: u16, value: f32) -> SourceGraph {
    let source: Vec<_> = (0..channels)
        .map(|channel| value * f32::from(channel + 1) / 64.0)
        .collect();
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "source".into(),
                channels,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", pin(1, "audio"));
    graph
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(3),
            |_| Some(clip(&source, channels)),
        )
        .unwrap()
}

#[test]
fn wide_graph_replacement_crossfades_every_channel_and_reclaims_off_thread() {
    for channels in [12, 64] {
        let width = usize::from(channels);
        let (mut audio, mut mixer, rx) = engine_channels(channels);
        let voice = audio
            .play(&constant(channels, 0.25), &PlayOptions::default())
            .unwrap();
        audio
            .replace_graph(voice, &constant(channels, 0.75), 3, Fade::linear(0.00009))
            .unwrap();
        let mut output = vec![0.0; 12 * width];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            for chunk in output.chunks_mut(5 * width) {
                let frames = chunk.len() / width;
                mixer.render(chunk, frames, width, 48_000);
                mixer.advance_clock(frames as u64);
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        for (frame, samples) in output.chunks_exact(width).enumerate() {
            let base = [0.25, 0.25, 0.25, 0.375, 0.5, 0.625, 0.75]
                .get(frame)
                .copied()
                .unwrap_or(0.75);
            for (channel, actual) in samples.iter().enumerate() {
                assert!((actual - base * (channel + 1) as f32 / 64.0).abs() < 1e-6);
            }
        }
        assert_eq!(
            audio.graph_replacement_state(voice).unwrap(),
            GraphReplacementState::Complete
        );
        assert_eq!(mixer.drain_reclaims(), 1);
    }
}
