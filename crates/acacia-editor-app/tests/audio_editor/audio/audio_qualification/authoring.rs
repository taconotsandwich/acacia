//! An event on the mix, made from the hub, and a source graph auditioned as it
//! is edited: each played from the file its window saved.

use acacia_audio::{AudioSourceGraphDefinition, AudioSourceGraphOptions};
use acacia_audio_source_graph::AudioEffectLookup;
use acacia_audio_source_graph::authoring::AudioGraphCompiler;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_graph::GraphSourceDocument;

use super::*;
use crate::audio_authoring::audio_graph::{GRAPH_PATH, add, connect, new_empty_graph, set_text};

const GRAPH_WINDOW: &str = "acacia-audio.graph";
const AUDITION_STATUS: &str = "graph-audition-status";
/// What the graph's oscillator is last set to.
const FREQUENCY: f32 = 880.0;
/// A second of the graph.
const GRAPH_FRAMES: usize = 48_000;

pub(super) fn event(flow: &mut Flow) {
    flow.visit(AUDIO_WINDOW, "audio-new-name");
    let editor = &mut flow.editor;
    editor.type_into("audio-new-name", "theme");
    editor.click("audio-new-event");
    editor.settle("the hub opens the new event", |editor| {
        editor.project.path().join(EVENT_PATH).exists() && editor.has("audio-doc-status")
    });
    editor.choose_panel("General");
    editor.type_into("event-clip", SOUND_REFERENCE);
    editor.settle_status("Unsaved changes");
    editor.type_into("event-bus", "Music");
    editor.settle("the panel names the bus", |editor| editor.shown("event-bus") == "Music");
    editor.save();

    let saved = flow.editor.disk(EVENT_PATH);
    let (mut stage, reference) = flow.stage();
    stage.start(&saved.replace(SOUND_REFERENCE, &reference), 1);
    assert_near(
        stage.rest(REST),
        LEVEL * EFFECT,
        "the saved event, through the effect on its bus",
    );
}

fn settle_audition(flow: &mut Flow, status: &str) {
    flow.editor.settle(&format!("the audition says {status}"), |editor| {
        editor.shown(AUDITION_STATUS) == status
    });
}

/// What the graph saved at `GRAPH_PATH` renders on the bus `on`.
fn graph_on(flow: &Flow, on: &str) -> Vec<f32> {
    let source = GraphSourceDocument::parse(flow.editor.disk(GRAPH_PATH).as_bytes()).unwrap();
    let compiled = AudioGraphCompiler::new()
        .compile_any_asset(&source.into_graph())
        .unwrap();
    let definition = AudioSourceGraphDefinition::from_runtime_bytes(&compiled.bytes).unwrap();
    let (mut stage, _) = flow.stage();
    let bus = bus(&stage, on);
    let graph = {
        let state_audio = stage.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        definition
            .prepare(
                &state.memory(),
                state
                    .processors()
                    .ok()
                    .map(|processors| processors as &dyn AudioEffectLookup),
                state.clock_handle().sample_rate(),
                AudioSourceGraphOptions::default(),
                |_| None,
            )
            .unwrap()
    };
    let options = AudioPlayOptions {
        bus,
        ..Default::default()
    };
    let mut audio = stage.app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    state.play(&graph, &options).unwrap();
    stage.settle_voices(1);
    stage.play(GRAPH_FRAMES)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, sample| sample.abs().max(peak))
}

/// How many times a second the samples rise through nothing.
fn cycles(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
        .count()
}

pub(super) fn source_graph(flow: &mut Flow) {
    flow.visit(GRAPH_WINDOW, "graph-new-name");
    new_empty_graph(&mut flow.editor);
    let oscillator = add(&flow.editor, "Oscillator", [100.0, 40.0]);
    let output = add(&flow.editor, "Output (Audio)", [420.0, 40.0]);
    connect(&flow.editor, (oscillator, "audio"), (output, "in"));
    flow.editor.click("graph-audition-start");
    settle_audition(flow, "Playing version 1.");
    set_text(&flow.editor, oscillator, "options.frequency", &FREQUENCY.to_string());
    settle_audition(flow, "Playing version 2.");
    flow.editor.click("graph-audition-stop");
    settle_audition(flow, "Stopped.");

    let on_master = graph_on(flow, "Master");
    let on_music = graph_on(flow, "Music");
    assert_near(
        cycles(&on_music) as f32,
        FREQUENCY,
        "the frequency the graph was last given",
    );
    assert_near(
        peak(&on_music),
        peak(&on_master) * EFFECT,
        "the graph through the effect on Music",
    );
}
