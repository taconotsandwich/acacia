use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
#[cfg(feature = "convolution")]
use acacia_audio_core::{AudioChannelMixMatrix, AudioCodec, AudioSpeaker, AudioSpeakerLayout};

use crate::AudioPlayable;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_voice::voice::granular::AudioGranularOptions;

use super::*;
#[cfg(feature = "convolution")]
use acacia_audio_core::SpeakerLayoutInternal;
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;

#[test]
fn graph_rejects_bus_detector_routes_without_a_mixer_history_input() {
    let effect: AudioEffectConfig = toml::from_str("type = \"MultibandDynamics\"\nsidechain = 0").unwrap();
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "source".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Effect {
                effect: effect.into(),
                channels: 1,
            },
        )
        .connect(pin(1, "audio"), pin(2, "audio"))
        .output("audio", pin(2, "audio"));
    let error = definition.validate_structure().unwrap_err();
    assert_eq!(error.node, Some(2));
    assert_eq!(error.pin.as_deref(), Some("effect.sidechain"));
    assert!(
        definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(16),
                |_| Some(clip(&[0.2; 32], 1)),
            )
            .is_err()
    );
}

#[cfg(feature = "convolution")]
#[test]
fn graph_impulse_validation_rejects_empty_streaming_and_mismatched_pcm() {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "source".into(),
                channels: 12,
                looping: false,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Effect {
                effect: AudioEffectConfig::ConvolutionReverb {
                    ir: "ir".into(),
                    mix: 1.0,
                    gain_db: 0.0,
                }
                .into(),
                channels: 12,
            },
        )
        .connect(pin(1, "audio"), pin(2, "audio"))
        .output("audio", pin(2, "audio"));
    for invalid in [
        clip(&[], 12),
        clip(&[1.0; 2], 2),
        Arc::new(acacia_audio_core::engine::streaming_clip(
            "ir.wav".into(),
            AudioCodec::Wav,
            48_000,
            12,
            1,
            1.0 / 48_000.0,
        )),
    ] {
        let error = definition
            .validate_assets(None, 48_000, |name| {
                Some(if name == "ir" {
                    invalid.clone()
                } else {
                    clip(&[1.0; 12], 12)
                })
            })
            .unwrap_err();
        assert_eq!(error.node, Some(2));
        assert_eq!(error.pin.as_deref(), Some("effect.ir"));
    }
}

#[cfg(feature = "convolution")]
#[test]
fn graph_convolution_reorders_named_impulses_and_preserves_tails() {
    for layout in [
        AudioSpeakerLayout::stereo(),
        AudioSpeakerLayout::new(vec![AudioSpeaker::FrontRight, AudioSpeaker::FrontLeft]).unwrap(),
        AudioSpeakerLayout::discrete(12).unwrap(),
        AudioSpeakerLayout::discrete(64).unwrap(),
    ] {
        let channels = layout.channels() as u16;
        let output_layout = AudioSpeakerLayout::for_channels(channels).unwrap();
        let width = usize::from(channels);
        let mut source = vec![0.0; 2 * width];
        source[..width].fill(1.0);
        let impulse: Vec<_> = (0..2)
            .flat_map(|frame| {
                (0..width).map(move |channel| (channel + 1) as f32 * 0.01 * if frame == 0 { 1.0 } else { -0.5 })
            })
            .collect();
        let mut ordered = impulse.clone();
        if layout.stereo_pair() == Some([1, 0]) {
            for frame in ordered.chunks_exact_mut(width) {
                frame.reverse();
            }
        }
        let ir: Arc<AudioClip> = Arc::new(
            AudioClip::buffered(ordered.into(), 48_000, channels, 2, 2.0 / 48_000.0)
                .with_speaker_layout(layout)
                .unwrap()
                .into(),
        );
        let mut definition = AudioSourceGraphDefinition::default();
        definition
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
                SourceGraphNodeKind::Effect {
                    effect: AudioEffectConfig::ConvolutionReverb {
                        ir: "ir".into(),
                        mix: 1.0,
                        gain_db: 0.0,
                    }
                    .into(),
                    channels,
                },
            )
            .connect(pin(1, "audio"), pin(2, "audio"))
            .output("audio", pin(2, "audio"));
        let graph = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(16),
                |name| {
                    Some(if name == "ir" {
                        ir.clone()
                    } else {
                        clip(&source, channels)
                    })
                },
            )
            .unwrap();
        let (mut audio, mut mixer, rx) = engine_channels(channels);
        audio
            .play(
                &graph,
                &AudioPlayOptions {
                    mix_matrix: Some(AudioChannelMixMatrix::for_layouts(&output_layout, &output_layout)),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut output = vec![0.0; 8 * width];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            for chunk in output.chunks_mut(3 * width) {
                let frames = chunk.len() / width;
                mixer.render(chunk, frames, width, 48_000);
                mixer.advance_clock(frames as u64);
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        for (index, sample) in output.iter().enumerate() {
            let expected = impulse.get(index).copied().unwrap_or(0.0);
            assert!(
                (sample - expected).abs() < 1e-5,
                "{channels}/{index}: {sample} != {expected}"
            );
        }
    }
}

#[test]
fn graph_clip_uses_the_same_resampler_as_clip_voices() {
    for channels in [1, 2, 12, 64] {
        let data: Vec<_> = (0..128)
            .flat_map(|i| (0..channels).map(move |c| ((i * (c + 1)) as f32 * 0.1).sin() * 0.25))
            .collect();
        let clip = AudioClip::buffered(data.into(), 44_100, channels as u16, 128, 128.0 / 44_100.0);
        for playback_rate in [0.5, 1.0, 1.5, 4.0] {
            let mut definition = AudioSourceGraphDefinition::default();
            definition
                .node(
                    1,
                    SourceGraphNodeKind::Clip {
                        clip: "source".into(),
                        channels: channels as u16,
                        looping: true,
                        autoplay: true,
                    },
                )
                .output("audio", pin(1, "audio"));
            let graph = definition
                .prepare(
                    &acacia_audio_core::AudioMemory::default(),
                    None,
                    48_000,
                    options(0),
                    |_| Some(Arc::new(clip.clone())),
                )
                .unwrap();
            let mut outputs = Vec::new();
            for source in [&clip as &dyn AudioPlayable, &graph as &dyn AudioPlayable] {
                let (mut audio, mut mixer, rx) = engine_channels(channels as u16);
                audio
                    .play(
                        source,
                        &AudioPlayOptions {
                            playback_rate,
                            looping: outputs.is_empty(),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                apply(&mut mixer, &rx);
                let mut output = vec![0.0; 512 * channels];
                for block in output.chunks_mut(64 * channels) {
                    mixer.render(block, 64, channels, 48_000);
                    mixer.advance_clock(64);
                }
                assert!(output.iter().any(|sample| sample.abs() > 0.01));
                outputs.push(output);
            }
            let error = outputs[0]
                .iter()
                .zip(&outputs[1])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(
                error < 1e-5,
                "channels {channels}, playback_rate {playback_rate}, error {error}"
            );
        }
    }
}

#[test]
fn graph_dsp_nodes_and_live_parameters_never_allocate_on_the_render_thread() {
    let configurations: Vec<AudioEffectConfig> = [
        "LowPass",
        "HighPass",
        "BandPass",
        "Notch",
        "LowShelf",
        "HighShelf",
        "Peaking",
        "Gain",
        "Pan",
        "Delay",
        "Compressor",
        "Limiter",
        "Gate",
        "Reverb",
        "Chorus",
        "Flanger",
        "Phaser",
        "Tremolo",
        "Distortion",
        "Bitcrusher",
        "Eq",
        "PitchShift",
        "Normalize",
        "MultibandDynamics",
        "Harmonizer",
    ]
    .into_iter()
    .map(|tag| toml::from_str(&format!("type = \"{tag}\"")).unwrap())
    .collect();
    #[cfg(feature = "convolution")]
    let configurations = {
        let mut values = configurations;
        values.push(toml::from_str("type = \"ConvolutionReverb\"\nir = \"ir\"").unwrap());
        values
    };
    for config in configurations {
        let kind = config.kind();
        let mut definition = AudioSourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "tone".into(),
                    channels: 2,
                    looping: true,
                    autoplay: true,
                },
            )
            .node(
                2,
                SourceGraphNodeKind::Effect {
                    effect: config.into(),
                    channels: 2,
                },
            )
            .node(
                3,
                SourceGraphNodeKind::Input {
                    name: "parameter".into(),
                    signal: AudioGraphSignal::Float,
                    default: Some(AudioGraphValue::Float(
                        acacia_audio_effects::engine::float_bounds(
                            &acacia_audio_effects::engine::effect_params(kind)[0],
                        )
                        .unwrap()
                        .2,
                    )),
                },
            )
            .connect(pin(1, "audio"), pin(2, "audio"))
            .connect(pin(3, "out"), pin(2, "param_0"))
            .output("audio", pin(2, "audio"));
        let program = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(64),
                |name| {
                    Some(if name == "ir" {
                        clip(&[1.0, 0.0, 0.5, 0.0], 1)
                    } else {
                        clip(&[0.1, 0.2].repeat(64), 2)
                    })
                },
            )
            .unwrap();
        let (mut audio, mut mixer, rx) = engine_channels(2);
        let voice = audio.play(&program, &AudioPlayOptions::default()).unwrap();
        audio
            .set_graph_value(
                voice,
                "parameter",
                AudioGraphValue::Float(
                    acacia_audio_effects::engine::float_bounds(&acacia_audio_effects::engine::effect_params(kind)[0])
                        .unwrap()
                        .0,
                ),
                32,
            )
            .unwrap();
        let mut output = [0.0; 128];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 64, 2, 48_000);
            mixer.advance_clock(64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0), "{kind:?}");
        assert!(output.iter().all(|value| value.is_finite()), "{kind:?}");
        audio.key_off(voice).unwrap();
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 64, 2, 48_000);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0), "{kind:?}");
        assert!(audio.voice_monitor(voice).unwrap().read().state.is_terminal());
    }
}

#[test]
fn graph_granular_node_reuses_the_generator_and_releases_on_key_off() {
    let data = clip(&[0.1; 512], 1);
    let granular = AudioGranularOptions {
        grain_seconds: 0.001,
        playback_rate: 0.0,
        ..Default::default()
    };
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Granular {
                clip: "grain".into(),
                options: granular,
                autoplay: true,
            },
        )
        .output("audio", pin(1, "audio"));
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(64),
            |_| Some(Arc::clone(&data)),
        )
        .unwrap();
    let (mut audio, mut mixer, rx) = engine_channels(2);
    let voice = audio.play(&program, &AudioPlayOptions::default()).unwrap();
    let mut expected = acacia_audio_voice::voice::granular::Granulator::new(
        &data,
        granular,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut output = [0.0; 128];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        mixer.render(&mut output, 64, 2, 48_000);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    for frame in output.as_chunks::<2>().0 {
        let expected = expected
            .sample(48_000, 1.0)
            .map(|sample| sample * std::f32::consts::FRAC_1_SQRT_2);
        for (actual, expected) in frame.iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-7);
        }
    }
    audio.key_off(voice).unwrap();
    apply(&mut mixer, &rx);
    mixer.render(&mut output, 64, 2, 48_000);
    assert!(audio.voice_monitor(voice).unwrap().read().state.is_terminal());
}
