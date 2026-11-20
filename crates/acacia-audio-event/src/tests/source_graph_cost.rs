use super::*;
use std::time::{Duration, Instant};

#[test]
#[ignore = "release-mode source graph cost measurement"]
#[allow(clippy::assertions_on_constants)] // Reject accidentally running a debug timing probe.
fn source_graph_callback_cost_by_channel_count() {
    assert!(
        !cfg!(debug_assertions),
        "run this measurement with --release"
    );
    const FRAMES: usize = 512;
    for (channels, voices, processors) in [
        (1, 32, true),
        (2, 32, true),
        (12, 8, true),
        (64, 4, true),
        (64, 4, false),
    ] {
        let width = usize::from(channels);
        let mut definition = SourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "tone".into(),
                    channels,
                    looping: true,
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
                SourceGraphNodeKind::Delay {
                    signal: GraphSignal::Audio { channels },
                    frames: 37,
                },
            )
            .node(
                4,
                SourceGraphNodeKind::Mix {
                    channels,
                    inputs: 2,
                },
            )
            .node(
                5,
                SourceGraphNodeKind::Effect {
                    channels,
                    effect: DspEffectConfig::LowPass {
                        cutoff: 8_000.0,
                        q: 0.707,
                    }
                    .into(),
                },
            )
            .connect(pin(1, "audio"), pin(2, "audio"))
            .connect(pin(2, "audio"), pin(3, "in"))
            .connect(pin(3, "out"), pin(4, "in_0"))
            .connect(pin(2, "audio"), pin(4, "in_1"))
            .connect(pin(4, "audio"), pin(5, "audio"))
            .output("audio", pin(5, "audio"));
        if !processors {
            definition.nodes.truncate(1);
            definition.connections.clear();
            definition.outputs.clear();
            definition.output("audio", pin(1, "audio"));
        }
        let source: Vec<_> = (0..FRAMES * width)
            .map(|index| ((index / width) as f32 * 0.11).sin() * 0.01)
            .collect();
        let graph = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(0),
                |_| Some(clip(&source, channels)),
            )
            .unwrap();
        let config = AudioConfig {
            mix_layout: Some(SpeakerLayout::for_channels(channels).unwrap()),
            buffer_size: FRAMES as u32,
            physical_voices: voices,
            virtual_voices: voices,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(128);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        for _ in 0..voices {
            audio.play(&graph, &PlayOptions::default()).unwrap();
        }
        apply(&mut mixer, &rx);
        let mut output = vec![0.0; FRAMES * width];
        let mut costs = Vec::with_capacity(128);
        for block in 0..144 {
            let start = Instant::now();
            mixer.render(&mut output, FRAMES, width, 48_000);
            mixer.advance_clock(FRAMES as u64);
            let elapsed = start.elapsed();
            if block >= 16 {
                costs.push(elapsed);
            }
            assert!(output.iter().all(|sample| sample.is_finite()));
            assert!(output.iter().any(|sample| sample.abs() > 0.001));
        }
        costs.sort_unstable();
        let average = costs.iter().sum::<Duration>() / costs.len() as u32;
        println!(
            "GRAPH_COST channels={channels} voices={voices} processors={processors} frames={FRAMES} avg_us={:.3} p50_us={:.3} p95_us={:.3} max_us={:.3} budget_us={:.3}",
            average.as_secs_f64() * 1e6,
            costs[costs.len() / 2].as_secs_f64() * 1e6,
            costs[costs.len() * 95 / 100].as_secs_f64() * 1e6,
            costs.last().unwrap().as_secs_f64() * 1e6,
            FRAMES as f64 / 48_000.0 * 1e6,
        );
    }
    let layout = SpeakerLayout::discrete(64).unwrap();
    let matrix = ChannelMixMatrix::for_layouts(&layout, &layout);
    let input = vec![0.01; FRAMES * 64];
    let mut output = vec![0.0; input.len()];
    let start = Instant::now();
    for _ in 0..128 * 4 * 2 {
        matrix
            .process(
                std::hint::black_box(&input),
                std::hint::black_box(&mut output),
            )
            .unwrap();
    }
    println!(
        "GRAPH_IDENTITY_MATRIX_COST channels=64 voices=4 passes=2 avg_us={:.3}",
        start.elapsed().as_secs_f64() * 1e6 / 128.0
    );
}
