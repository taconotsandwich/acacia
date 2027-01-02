use super::*;
use acacia_audio_core::engine::AudioClipInternal;

const FRAMES: usize = 6_000;

/// One clip of `clip_rate` whose play, stop and rate pins are named inputs,
/// and which starts over by itself every 1,777 frames.
fn graph(clip_rate: u32, looping: bool) -> acacia_audio_source_graph::AudioSourceGraph {
    let mut definition = AudioSourceGraphDefinition::default();
    let input = |name: &str, signal, default| SourceGraphNodeKind::Input {
        name: name.into(),
        signal,
        default,
    };
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping,
                autoplay: false,
            },
        )
        .node(2, input("play", AudioGraphSignal::Trigger, None))
        .node(3, input("stop", AudioGraphSignal::Trigger, None))
        .node(
            4,
            input("rate", AudioGraphSignal::Float, Some(AudioGraphValue::Float(1.0))),
        )
        .node(
            5,
            SourceGraphNodeKind::Interval {
                seconds: 1_777.0 / 48_000.0,
            },
        )
        .node(6, SourceGraphNodeKind::TriggerMerge { inputs: 2 })
        .connect(pin(2, "out"), pin(6, "in_0"))
        .connect(pin(5, "out"), pin(6, "in_1"))
        .connect(pin(6, "out"), pin(1, "play"))
        .connect(pin(3, "out"), pin(1, "stop"))
        .connect(pin(4, "out"), pin(1, "rate"))
        .output("audio", pin(1, "audio"));
    let samples: Vec<f32> = (0..1_001)
        .map(|frame| 0.3 + (frame as f32 * 0.07).sin() * 0.25)
        .collect();
    let clip = Arc::new(AudioClip::buffered(
        samples.into(),
        clip_rate,
        1,
        1_001,
        1_001.0 / f64::from(clip_rate),
    ));
    definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(0),
            |_| Some(clip.clone()),
        )
        .unwrap()
}

/// Plays the graph with its pins written on exact samples, `callback` frames
/// at a time.
fn play(graph: &acacia_audio_source_graph::AudioSourceGraph, callback: usize) -> Vec<f32> {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        buffer_size: 1_024,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let voice = audio.play(graph, &AudioPlayOptions::default()).unwrap();
    audio.trigger_graph(voice, "play", 5).unwrap();
    for (at, rate) in [(300, 0.5), (433, 1.0), (640, 1.3), (2_500, 0.0), (2_600, 1.0)] {
        audio
            .set_graph_value(voice, "rate", AudioGraphValue::Float(rate), at)
            .unwrap();
    }
    audio.trigger_graph(voice, "stop", 3_000).unwrap();
    audio.trigger_graph(voice, "play", 3_101).unwrap();
    apply(&mut mixer, &rx);
    let mut output = vec![f32::NAN; FRAMES];
    for block in output.chunks_mut(callback) {
        render(&mut mixer, block);
    }
    output
}

#[test]
fn a_clip_sounds_the_same_whatever_the_frames_per_callback() {
    for clip_rate in [48_000, 44_100] {
        for looping in [false, true] {
            let graph = graph(clip_rate, looping);
            let expected = play(&graph, 1);
            for callback in [7, 64, 256, 480, 1_024] {
                let actual = play(&graph, callback);
                for (frame, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
                    assert_eq!(
                        actual.to_bits(),
                        expected.to_bits(),
                        "clip at {clip_rate}, looping {looping}, {callback} frames a callback, frame {frame}"
                    );
                }
            }
            // Every sample of the clip is above 0.04, so silence marks where it
            // does not play.
            let silent = |frames: std::ops::Range<usize>| expected[frames].iter().all(|sample| *sample == 0.0);
            let sounds = |frames: std::ops::Range<usize>| expected[frames].iter().all(|sample| *sample > 0.03);
            assert!(silent(0..5) && sounds(5..300));
            assert!(silent(2_500..2_600));
            assert!(silent(3_000..3_101) && sounds(3_101..3_400));
            if looping {
                assert!(sounds(5..2_500) && sounds(2_600..3_000) && sounds(3_101..FRAMES));
            }
        }
    }
}
