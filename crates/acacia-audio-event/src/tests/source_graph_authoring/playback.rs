//! The rendered proof: an authored graph and its programmatic twin play the
//! same samples through the real mixer.

use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind as Kind;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use std::sync::Arc;

use super::*;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioConfig, source_graph::SourceGraphOptions,
    state::options::PlayOptions,
};

mod sources;

fn tone_clip() -> Arc<AudioClip> {
    let samples = (0..4_800)
        .map(|frame| (frame as f32 * 0.03).sin() * 0.5)
        .collect::<Vec<f32>>();
    let frames = samples.len() as u64;
    Arc::new(AudioClip::buffered(
        samples.into(),
        48_000,
        1,
        frames,
        frames as f64 / 48_000.0,
    ))
}

/// `graph` played from the first frame, with `control` applied before it
/// starts, rendered for `frames`.
fn render(
    graph: &SourceGraphDefinition,
    frames: usize,
    control: impl Fn(&mut AudioState, acacia_audio_core::VoiceId),
) -> Vec<f32> {
    let prepared = graph
        .prepare(
            &AudioMemory::default(),
            None,
            48_000,
            SourceGraphOptions {
                tail_seconds: 0.0,
                control_capacity: 8,
            },
            |_| Some(tone_clip()),
        )
        .unwrap();
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::for_channels(1).unwrap()),
        buffer_size: 64,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded::<AudioCommand>(64);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let voice = audio.play(&prepared, &PlayOptions::default()).unwrap();
    control(&mut audio, voice);
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
    let mut output = vec![0.0; frames];
    for block in output.chunks_mut(64) {
        mixer.render(block, block.len(), 1, 48_000);
        mixer.advance_clock(block.len() as u64);
    }
    output
}

fn assert_identical(authored: &[f32], programmatic: &[f32]) {
    assert!(
        authored.iter().any(|sample| sample.abs() > 1e-3),
        "the rendered graph is silent"
    );
    let authored_bits = authored.iter().map(|sample| sample.to_bits());
    let programmatic_bits = programmatic.iter().map(|sample| sample.to_bits());
    assert!(
        authored_bits.eq(programmatic_bits),
        "PCM differs from the programmatic graph"
    );
}

#[test]
fn rendered_output_equals_the_programmatic_graph() {
    let clip = clip_id();
    let authored = compiled(&authored_tour(clip));
    let programmatic = programmatic_tour(&clip.to_string());

    assert_identical(
        &render(&authored, 4_800, |_, _| {}),
        &render(&programmatic, 4_800, |_, _| {}),
    );
}

#[test]
fn rendered_output_equals_the_programmatic_graph_through_named_inputs() {
    let clip = clip_id();
    let authored = compiled(&authored_tour(clip));
    let programmatic = programmatic_tour(&clip.to_string());
    // Boost past the limit so the value paths switch the interval, gate and
    // select on, and bend the clip rate as it is sampled.
    let control = |audio: &mut AudioState, voice| {
        audio
            .set_graph_value(voice, "boost", GraphValue::Float(4.0), 256)
            .unwrap();
        audio
            .set_graph_value(voice, "rate", GraphValue::Float(1.5), 128)
            .unwrap();
    };
    let controlled = render(&authored, 4_800, control);

    assert_identical(&controlled, &render(&programmatic, 4_800, control));
    assert_ne!(
        controlled,
        render(&authored, 4_800, |_, _| {}),
        "the named inputs changed nothing"
    );
}

#[test]
fn feedback_through_an_explicit_delay_recirculates_like_the_programmatic_graph() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let mix = doc.node("mix", &[("channels", count(1)), ("inputs", count(2))]);
    let echo = doc.node(
        "delay",
        &[
            ("signal", signal_value(Keys::SIGNAL_AUDIO)),
            ("channels", count(1)),
            ("frames", count(48)),
        ],
    );
    doc.retype(echo, "in", Keys::TYPE_AUDIO);
    doc.retype(echo, "out", Keys::TYPE_AUDIO);
    let decay = doc.node("gain", &[("channels", count(1)), ("gain", float(0.5))]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (mix, "in_0"));
    doc.connect((decay, "audio"), (mix, "in_1"));
    doc.connect((mix, "audio"), (echo, "in"));
    doc.connect((echo, "out"), (decay, "audio"));
    doc.connect((mix, "audio"), (audio, Keys::OUTPUT_PIN));

    let mut programmatic = SourceGraphDefinition::default();
    programmatic
        .node(
            1,
            Kind::Oscillator {
                options: Default::default(),
            },
        )
        .node(
            2,
            Kind::Mix {
                channels: 1,
                inputs: 2,
            },
        )
        .node(
            3,
            Kind::Delay {
                signal: GraphSignal::Audio { channels: 1 },
                frames: 48,
            },
        )
        .node(
            4,
            Kind::Gain {
                channels: 1,
                gain: 0.5,
            },
        )
        .connect(pin(1, "audio"), pin(2, "in_0"))
        .connect(pin(4, "audio"), pin(2, "in_1"))
        .connect(pin(2, "audio"), pin(3, "in"))
        .connect(pin(3, "out"), pin(4, "audio"))
        .output("audio", pin(2, "audio"));

    let authored = compiled(&doc.graph);
    assert_eq!(authored, programmatic);
    assert_eq!(authored.structure_layout().unwrap().delay_samples, 48);

    let rendered = render(&authored, 2_048, |_, _| {});
    assert_identical(&rendered, &render(&programmatic, 2_048, |_, _| {}));
    // The loop adds nothing until the delay has filled, and changes the signal
    // from then on.
    let mut dry = SourceGraphDefinition::default();
    dry.node(
        1,
        Kind::Oscillator {
            options: Default::default(),
        },
    )
    .output("audio", pin(1, "audio"));
    let dry = render(&dry, 2_048, |_, _| {});
    assert_eq!(rendered[..48], dry[..48]);
    assert_ne!(rendered[49..], dry[49..]);
}

#[test]
fn the_runtime_memory_budget_still_applies_to_an_authored_delay() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let echo = doc.node(
        "delay",
        &[
            ("signal", signal_value(Keys::SIGNAL_AUDIO)),
            ("channels", count(1)),
            ("frames", count(4_096)),
        ],
    );
    doc.retype(echo, "in", Keys::TYPE_AUDIO);
    doc.retype(echo, "out", Keys::TYPE_AUDIO);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (echo, "in"));
    doc.connect((echo, "out"), (audio, Keys::OUTPUT_PIN));
    let memory = AudioMemory::default();
    memory.set_limit(None, 1_024).unwrap();

    let result = compiled(&doc.graph).prepare(
        &memory,
        None,
        48_000,
        SourceGraphOptions {
            tail_seconds: 0.0,
            control_capacity: 8,
        },
        |_| None,
    );

    assert!(matches!(
        result,
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
}
