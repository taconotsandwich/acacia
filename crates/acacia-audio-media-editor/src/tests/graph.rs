//! The palette's graphs in the audition's engine, with no device: what it
//! renders is what the running graph is.

use std::path::PathBuf;

use acacia_audio_source_graph::authoring::{AudioGraphDescriptorKeys as Keys, AudioGraphSchema};
use acacia_core::PortDirection;
use acacia_graph::{
    EdgeId, GraphDocument, GraphEdge, GraphEndpoint, GraphNode, GraphSchema, GraphSchemaProvider, GraphValue,
    descriptor,
};

use super::{AudioGraphEditorSchema, EMPTY_TEMPLATE, TONE_TEMPLATE};
use crate::preview::graph::{Audition, AuditionEngine, AuditionProgram, GraphAuditionError, compile_audition};
use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};

/// More than the replacement's crossfade.
const FRAMES: usize = 4_800;
const CLIP_ID: &str = "7d0f8b52-3a77-4c1e-9a55-0c1f2a9bd001";

fn asset(id: &str) -> GraphValue {
    GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: id.parse().unwrap(),
        expected: None,
    })
}

fn template(key: &str) -> GraphDocument {
    AudioGraphEditorSchema
        .schema()
        .templates
        .iter()
        .find(|template| template.reference.key.as_str() == key)
        .unwrap()
        .instantiate("Audition")
}

/// A graph under construction from the palette the editor offers.
struct Built {
    palette: GraphSchema,
    graph: GraphDocument,
}

impl Built {
    fn new() -> Self {
        Self {
            palette: AudioGraphEditorSchema.schema(),
            graph: template(EMPTY_TEMPLATE),
        }
    }

    /// Adds the palette's entry `title`, and returns its index.
    fn node(&mut self, title: &str) -> usize {
        let node = self
            .palette
            .nodes
            .iter()
            .find(|entry| entry.title == title)
            .unwrap_or_else(|| panic!("the palette has no {title}"))
            .instantiate([0.0, 0.0], None)
            .unwrap();
        self.graph.nodes.push(node);
        self.graph.nodes.len() - 1
    }

    fn set(&mut self, node: usize, field: &str, value: GraphValue) {
        self.graph.nodes[node]
            .properties
            .insert(descriptor(&Keys::property(field)).unwrap().key, value);
    }

    fn connect(&mut self, from: (usize, &str), to: (usize, &str)) {
        let source = port(&self.graph.nodes[from.0], PortDirection::Output, from.1);
        let target = port(&self.graph.nodes[to.0], PortDirection::Input, to.1);
        let kind = match source.1.as_str() {
            Keys::TYPE_AUDIO => Keys::EDGE_AUDIO,
            Keys::TYPE_TRIGGER => Keys::EDGE_TRIGGER,
            _ => Keys::EDGE_VALUE,
        };
        let edge = GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(kind).unwrap(),
            from: GraphEndpoint {
                node: self.graph.nodes[from.0].id,
                port: Some(source.0),
            },
            to: GraphEndpoint {
                node: self.graph.nodes[to.0].id,
                port: Some(target.0),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        };
        self.graph.edges.push(edge);
    }
}

fn port(node: &GraphNode, direction: PortDirection, pin: &str) -> (acacia_graph::PortId, String) {
    let suffix = format!(".{pin}");
    let port = node
        .ports
        .iter()
        .find(|port| port.direction == direction && port.definition.key.as_str().ends_with(&suffix))
        .unwrap_or_else(|| panic!("{} has no pin '{pin}'", node.kind.key));
    (port.id, port.data_type.key.as_str().to_string())
}

fn program(graph: &GraphDocument) -> AuditionProgram {
    compile_audition(graph, |key| Err(format!("no file for {key}").into())).unwrap()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, sample| sample.abs().max(peak))
}

fn manual_engine() -> AuditionEngine {
    AuditionEngine::start(PreviewOutput::Manual).unwrap()
}

/// Render until the engine says `status`, so a slow machine still passes.
fn render_until(engine: &mut AuditionEngine, status: &str) {
    for _ in 0..100 {
        engine.render(FRAMES);
        if engine.status() == status {
            return;
        }
    }
    panic!("the engine says {:?}, not {status:?}", engine.status());
}

#[test]
fn replacing_the_running_graph_changes_what_it_renders() {
    let mut engine = manual_engine();
    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    assert_eq!(engine.status(), "Playing version 1.");
    assert_eq!(peak(&engine.render(FRAMES)), 0.0, "an empty graph is silent");

    engine.submit(program(&template(TONE_TEMPLATE))).unwrap();
    render_until(&mut engine, "Playing version 2.");
    assert!(peak(&engine.render(FRAMES)) > 0.05, "the tone took over");

    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    render_until(&mut engine, "Playing version 3.");
    assert_eq!(peak(&engine.render(FRAMES)), 0.0, "and silence took it back");
}

#[test]
fn versions_arriving_during_a_replacement_leave_the_newest() {
    let mut engine = manual_engine();
    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    engine.render(FRAMES);

    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    engine.submit(program(&template(TONE_TEMPLATE))).unwrap();
    render_until(&mut engine, "Playing version 3.");
    assert!(peak(&engine.render(FRAMES)) > 0.05);
}

/// A version that cannot run leaves the old one sounding, and says why.
#[test]
fn what_cannot_replace_the_running_graph_keeps_it_sounding() {
    let mut engine = manual_engine();
    engine.submit(program(&template(TONE_TEMPLATE))).unwrap();
    engine.render(FRAMES);
    let sounding = |engine: &mut AuditionEngine| peak(&engine.render(FRAMES)) > 0.05;
    assert!(sounding(&mut engine));

    // It does not compile.
    let mut broken = Built::new();
    broken.node("Output (Audio)");
    let error = compile_audition(&broken.graph, |_| unreachable!()).err().unwrap();
    assert!(
        matches!(
            &error,
            GraphAuditionError::Compile(failure)
                if failure
                    .diagnostics
                    .iter()
                    .find(|diagnostic| diagnostic.severity == acacia_core::DiagnosticSeverity::Error)
                    .is_some_and(|diagnostic| diagnostic.code == "audio.output_source")
        ),
        "{error}"
    );
    engine.keep(error.to_string());
    assert!(
        engine
            .status()
            .starts_with("Kept the running graph: audio.output_source:")
    );
    assert!(sounding(&mut engine));

    // It compiles, for a voice of two channels.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("stereo.wav");
    std::fs::write(&file, loud_wav(2, 4_800)).unwrap();
    let mut stereo = Built::new();
    let clip = stereo.node("Clip");
    stereo.set(clip, "clip", asset(CLIP_ID));
    stereo.set(clip, "channels", GraphValue::U64(2));
    let output = stereo.node("Output (Audio)");
    stereo.connect((clip, "audio"), (output, "in"));
    let found = compile_audition(&stereo.graph, |_| Ok(file.clone())).unwrap();
    let reason = engine.submit(found).unwrap_err();
    assert!(reason.contains("channel count"), "{reason}");
    engine.keep(reason);
    assert!(sounding(&mut engine));

    // It compiles, and the runtime wants a subgraph to feed its audio.
    let mut open_input = Built::new();
    let input = open_input.node("Input (Audio)");
    let output = open_input.node("Output (Audio)");
    open_input.connect((input, "out"), (output, "in"));
    let reason = engine.submit(program(&open_input.graph)).unwrap_err();
    assert!(reason.contains("subgraph"), "{reason}");
    assert!(sounding(&mut engine));

    // It compiles, with no audio for the voice to play.
    let mut value = Built::new();
    let constant = value.node("Constant (Float)");
    let output = value.node("Output (Float)");
    value.connect((constant, "out"), (output, "in"));
    assert!(engine.submit(program(&value.graph)).is_err());
    assert!(sounding(&mut engine));

    // The next good version clears the reason.
    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    render_until(&mut engine, "Playing version 2.");
    assert_eq!(peak(&engine.render(FRAMES)), 0.0);
}

#[test]
fn a_first_version_that_cannot_play_says_there_is_nothing() {
    let mut engine = manual_engine();
    engine.keep("audio.source_graph: no outputs".to_owned());
    assert_eq!(engine.status(), "Nothing to play: audio.source_graph: no outputs");
    engine.submit(program(&template(EMPTY_TEMPLATE))).unwrap();
    assert_eq!(engine.status(), "Playing version 1.");
}

#[test]
fn the_wind_and_modal_sources_sound_from_their_defaults() {
    let mut wind = Built::new();
    let source = wind.node("Wind");
    let output = wind.node("Output (Audio)");
    wind.connect((source, "audio"), (output, "in"));

    let mut modal = Built::new();
    let start = modal.node("On Start");
    let source = modal.node("Modal Impact");
    let output = modal.node("Output (Audio)");
    modal.connect((start, "out"), (source, "strike"));
    modal.connect((source, "audio"), (output, "in"));

    for (name, built) in [("wind", wind), ("modal", modal)] {
        let mut engine = manual_engine();
        engine.submit(program(&built.graph)).unwrap();
        let loudest = (0..10).fold(0.0_f32, |loudest, _| loudest.max(peak(&engine.render(FRAMES))));
        assert!(loudest > 0.0, "{name} is silent");
    }
}

#[test]
fn a_clip_plays_from_the_file_its_asset_locates() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("clip.wav");
    std::fs::write(&file, loud_wav(1, 48_000)).unwrap();

    let mut built = Built::new();
    let clip = built.node("Clip");
    built.set(clip, "clip", asset(CLIP_ID));
    let output = built.node("Output (Audio)");
    built.connect((clip, "audio"), (output, "in"));

    let mut asked = Vec::new();
    let found = compile_audition(&built.graph, |key| {
        asked.push(key.to_owned());
        Ok(PathBuf::from(&file))
    })
    .unwrap();
    assert_eq!(asked, [CLIP_ID]);

    let mut engine = manual_engine();
    engine.submit(found).unwrap();
    let loudest = (0..10).fold(0.0_f32, |loudest, _| loudest.max(peak(&engine.render(FRAMES))));
    assert!(loudest > 0.05, "the clip is silent");

    // A file the engine cannot read is its reason to refuse the version.
    let found = compile_audition(&built.graph, |_| Ok(folder.path().join("gone.wav"))).unwrap();
    assert!(manual_engine().submit(found).is_err());
}

/// A voice that has played out leaves room: the next version starts it over.
#[test]
fn a_finished_graph_gives_way_to_the_next_version() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("clip.wav");
    std::fs::write(&file, loud_wav(1, 480)).unwrap();

    let mut built = Built::new();
    let clip = built.node("Clip");
    built.set(clip, "clip", asset(CLIP_ID));
    let output = built.node("Output (Audio)");
    built.connect((clip, "audio"), (output, "in"));
    let finished = built.node("Output (Trigger)");
    built.connect((clip, "finished"), (finished, "in"));
    let found = compile_audition(&built.graph, |_| Ok(file.clone())).unwrap();

    let mut engine = manual_engine();
    engine.submit(found).unwrap();
    render_until(&mut engine, "Finished.");
    assert_eq!(peak(&engine.render(FRAMES)), 0.0);

    engine.submit(program(&template(TONE_TEMPLATE))).unwrap();
    assert_eq!(engine.status(), "Playing version 2.");
    assert!(peak(&engine.render(FRAMES)) > 0.05);
}

/// A machine with no device hears why, where the author looks.
#[test]
fn an_output_that_cannot_open_is_what_the_audition_says() {
    set_preview_output(PreviewOutput::Unavailable);
    let audition = Audition::start().unwrap();

    acacia_benchmark_support::wait_until("audition did not report its output failure", None, || {
        (audition.status().starts_with("No sound: ")).then_some(())
    });
}

/// A 16-bit clip at 48 kHz, at a quarter of full scale.
fn loud_wav(channels: u16, frames: u32) -> Vec<u8> {
    let frame = u32::from(channels) * 2;
    let data = frames * frame;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&(48_000 * frame).to_le_bytes());
    bytes.extend_from_slice(&(frame as u16).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for _ in 0..data / 2 {
        bytes.extend_from_slice(&8_192i16.to_le_bytes());
    }
    bytes
}

#[test]
fn the_editor_offers_the_palette_and_reports_the_compilers_diagnostics() {
    let domain = AudioGraphSchema.schema();
    let offered = AudioGraphEditorSchema.schema();
    assert!(offered.nodes.len() > domain.nodes.len());
    assert!(offered.nodes.iter().any(|entry| entry.title == "Select (Trigger)"));

    let mut diagnostics = acacia_graph::GraphDiagnostics::new();
    let mut broken = Built::new();
    broken.node("Output (Audio)");
    AudioGraphEditorSchema.validate(&broken.graph, &mut diagnostics);
    assert!(diagnostics.iter().any(|found| found.code == "audio.output_source"));
}
