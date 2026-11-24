use acacia_audio_core::channels::ChannelMixMatrix;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::source_graph::GraphPin;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::SourceGraph;
use acacia_audio_mixer::source_graph::SourceGraphOptions;
use acacia_audio_mixer::state::options::PlayOptions;

use acacia_audio_mixer::command::AudioCommand;
use std::sync::Arc;

pub(super) const FRAMES: usize = 512;
pub(super) const WARMUP_BLOCKS: usize = 16;
pub(super) const MEASURED_BLOCKS: usize = 128;
pub(super) const CONFIGURATIONS: [(u16, u32, bool); 5] = [
    (1, 32, true),
    (2, 32, true),
    (12, 8, true),
    (64, 4, true),
    (64, 4, false),
];

fn pin(node: u32, name: &str) -> GraphPin {
    GraphPin::new(node, name)
}

fn clip(data: &[f32], channels: u16) -> Arc<AudioClip> {
    Arc::new(AudioClip::buffered(
        data.to_vec().into(),
        48_000,
        channels,
        (data.len() / usize::from(channels)) as u64,
        data.len() as f64 / f64::from(channels) / 48_000.0,
    ))
}

fn options() -> SourceGraphOptions {
    SourceGraphOptions {
        tail_seconds: 0.0,
        control_capacity: 8,
    }
}

fn apply(mixer: &mut MixerEngine, commands: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = commands.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

pub(super) fn prepare((channels, voices, processors): (u16, u32, bool)) -> Workload {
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
            options(),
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
    _graph: SourceGraph,
    mixer: MixerEngine,
    output: Vec<f32>,
    width: usize,
}

impl Workload {
    pub(super) fn callback(&mut self) -> &[f32] {
        self.mixer
            .render(&mut self.output, FRAMES, self.width, 48_000);
        self.mixer.advance_clock(FRAMES as u64);
        &self.output
    }
}

pub(super) struct IdentityMatrix {
    matrix: ChannelMixMatrix,
    input: Vec<f32>,
    output: Vec<f32>,
}

pub(super) fn identity_matrix() -> IdentityMatrix {
    let layout = SpeakerLayout::discrete(64).unwrap();
    let matrix = ChannelMixMatrix::for_layouts(&layout, &layout);
    let input = vec![0.01; FRAMES * 64];
    let output = vec![0.0; input.len()];
    IdentityMatrix {
        matrix,
        input,
        output,
    }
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
