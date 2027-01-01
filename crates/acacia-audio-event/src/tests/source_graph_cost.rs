use acacia_audio_core::channels::AudioChannelMixMatrix;
use acacia_audio_core::channels::AudioSpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::AudioSourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_source_graph::GraphMath;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

use acacia_audio_mixer::command::AudioCommand;
use std::sync::Arc;

pub(super) const FRAMES: usize = 512;
pub(super) const WARMUP_BLOCKS: usize = 16;
pub(super) const MEASURED_BLOCKS: usize = 128;

#[derive(Clone, Copy)]
pub(super) struct Configuration {
    channels: u16,
    voices: u32,
    processors: bool,
    clip_rate: u32,
    /// An oscillator moves the clip's rate pin on every frame.
    rate_modulated: bool,
}

const PROCESSED: Configuration = Configuration {
    channels: 1,
    voices: 32,
    processors: true,
    clip_rate: 48_000,
    rate_modulated: false,
};

pub(super) const CONFIGURATIONS: [Configuration; 8] = [
    PROCESSED,
    Configuration {
        channels: 2,
        ..PROCESSED
    },
    Configuration {
        channels: 12,
        voices: 8,
        ..PROCESSED
    },
    Configuration {
        channels: 64,
        voices: 4,
        ..PROCESSED
    },
    Configuration {
        channels: 64,
        voices: 4,
        processors: false,
        ..PROCESSED
    },
    Configuration {
        clip_rate: 44_100,
        ..PROCESSED
    },
    Configuration {
        channels: 2,
        clip_rate: 44_100,
        ..PROCESSED
    },
    Configuration {
        rate_modulated: true,
        ..PROCESSED
    },
];

fn pin(node: u32, name: &str) -> AudioGraphPin {
    AudioGraphPin::new(node, name)
}

fn clip(data: &[f32], channels: u16, rate: u32) -> Arc<AudioClip> {
    Arc::new(AudioClip::buffered(
        data.to_vec().into(),
        rate,
        channels,
        (data.len() / usize::from(channels)) as u64,
        data.len() as f64 / f64::from(channels) / f64::from(rate),
    ))
}

fn options() -> AudioSourceGraphOptions {
    AudioSourceGraphOptions {
        tail_seconds: 0.0,
        control_capacity: 8,
    }
}

fn apply(mixer: &mut MixerEngine, commands: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = commands.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

pub(super) fn prepare(configuration: Configuration) -> Workload {
    let Configuration {
        channels,
        voices,
        processors,
        clip_rate,
        rate_modulated,
    } = configuration;
    let width = usize::from(channels);
    let mut definition = AudioSourceGraphDefinition::default();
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
        .node(2, SourceGraphNodeKind::Gain { channels, gain: 0.5 })
        .node(
            3,
            SourceGraphNodeKind::Delay {
                signal: AudioGraphSignal::Audio { channels },
                frames: 37,
            },
        )
        .node(4, SourceGraphNodeKind::Mix { channels, inputs: 2 })
        .node(
            5,
            SourceGraphNodeKind::Effect {
                channels,
                effect: AudioEffectConfig::LowPass {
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
    if rate_modulated {
        definition
            .node(
                6,
                SourceGraphNodeKind::Oscillator {
                    options: AudioOscillatorOptions {
                        frequency: 5.0,
                        ..Default::default()
                    },
                },
            )
            .node(
                7,
                SourceGraphNodeKind::Constant {
                    value: AudioGraphValue::Float(1.5),
                },
            )
            .node(
                8,
                SourceGraphNodeKind::Math {
                    operation: GraphMath::Add,
                },
            )
            .connect(pin(6, "value"), pin(8, "a"))
            .connect(pin(7, "out"), pin(8, "b"))
            .connect(pin(8, "out"), pin(1, "rate"));
    }
    let source: Vec<_> = (0..FRAMES * width)
        .map(|index| ((index / width) as f32 * 0.11).sin() * 0.01)
        .collect();
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(),
            |_| Some(clip(&source, channels, clip_rate)),
        )
        .unwrap();
    let config = AudioMixerSettings {
        mix_layout: Some(AudioSpeakerLayout::for_channels(channels).unwrap()),
        buffer_size: FRAMES as u32,
        physical_voices: voices,
        virtual_voices: voices,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(128);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    for _ in 0..voices {
        audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    }
    apply(&mut mixer, &rx);
    let output = vec![0.0; FRAMES * width];
    Workload {
        _audio: audio,
        _commands: rx,
        _graph: graph,
        mixer,
        output,
        width,
    }
}

pub(super) struct Workload {
    _audio: AudioState,
    _commands: crossbeam_channel::Receiver<AudioCommand>,
    _graph: AudioSourceGraph,
    mixer: MixerEngine,
    output: Vec<f32>,
    width: usize,
}

impl Workload {
    pub(super) fn callback(&mut self) -> &[f32] {
        self.mixer.render(&mut self.output, FRAMES, self.width, 48_000);
        self.mixer.advance_clock(FRAMES as u64);
        &self.output
    }
}

pub(super) struct IdentityMatrix {
    matrix: AudioChannelMixMatrix,
    input: Vec<f32>,
    output: Vec<f32>,
}

pub(super) fn identity_matrix() -> IdentityMatrix {
    let layout = AudioSpeakerLayout::discrete(64).unwrap();
    let matrix = AudioChannelMixMatrix::for_layouts(&layout, &layout);
    let input = vec![0.01; FRAMES * 64];
    let output = vec![0.0; input.len()];
    IdentityMatrix { matrix, input, output }
}

impl IdentityMatrix {
    pub(super) fn process(&mut self) -> &[f32] {
        self.matrix
            .process(
                std::hint::black_box(&self.input),
                std::hint::black_box(&mut self.output),
            )
            .unwrap();
        &self.output
    }
}

#[test]
fn source_graph_callbacks_remain_finite_and_audible_at_every_channel_width() {
    for configuration in CONFIGURATIONS {
        let mut workload = prepare(configuration);
        for _ in 0..WARMUP_BLOCKS + MEASURED_BLOCKS {
            let output = workload.callback();
            assert!(output.iter().all(|sample| sample.is_finite()));
            assert!(output.iter().any(|sample| sample.abs() > 0.001));
        }
    }
}

#[test]
fn the_wide_identity_matrix_preserves_every_sample() {
    let mut workload = identity_matrix();
    for _ in 0..MEASURED_BLOCKS * 4 * 2 {
        assert!(workload.process().iter().all(|sample| *sample == 0.01));
    }
}
