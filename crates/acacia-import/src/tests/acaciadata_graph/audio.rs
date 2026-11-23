//! An authored Audio Graph through the importer: the document on disk bakes to
//! the asset the runtime loads, equal to the programmatic graph.

use acacia_asset::Importer;
use acacia_audio::{GraphPin, SourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_device::source_graph::SourceGraphLoader;
use acacia_audio_mixer::source_graph::authoring::AudioGraphCompiler;
use acacia_core::Asset;
use acacia_loader::{AssetLoader, LoadContext};

use super::*;

const AUTHORED_AUDIO_GRAPH: &str = r#"type = "Graph"
schema = "acacia.graph.v1"
format_version = 1
graph_id = "11111111-1111-4111-8111-111111111111"
domain = "acacia.audio"
domain_version = 1

[[nodes]]
id = "22222222-2222-4222-8222-222222222222"
kind = "acacia.audio.node.clip"
kind_version = 1
position = [10.0, 20.0]

[nodes.properties."acacia.audio.property.clip"]
kind = "asset"

[nodes.properties."acacia.audio.property.clip".value]
asset = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"

[nodes.properties."acacia.audio.property.channels"]
kind = "u64"
value = 1

[[nodes.ports]]
id = "33333333-3333-4333-8333-333333333333"
definition = "acacia.audio.port.clip.out.audio"
direction = "output"
data_type = "acacia.audio.type.audio"
capacity = "multi"
order = 0

[[nodes]]
id = "44444444-4444-4444-8444-444444444444"
kind = "acacia.audio.node.output"
kind_version = 1
position = [300.0, 20.0]

[nodes.properties."acacia.audio.property.name"]
kind = "string"
value = "audio"

[[nodes.ports]]
id = "55555555-5555-4555-8555-555555555555"
definition = "acacia.audio.port.output.in.in"
direction = "input"
data_type = "acacia.audio.type.audio"
capacity = "single"
order = 0

[[edges]]
id = "66666666-6666-4666-8666-666666666666"
kind = "acacia.audio.edge.audio"

[edges.from]
node = "22222222-2222-4222-8222-222222222222"
port = "33333333-3333-4333-8333-333333333333"

[edges.to]
node = "44444444-4444-4444-8444-444444444444"
port = "55555555-5555-4555-8555-555555555555"
"#;

fn clip_id() -> AssetId {
    "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".parse().unwrap()
}

fn importer() -> AcaciaDataImporter {
    let mut registry = GraphCompilerRegistry::new();
    registry
        .register(Arc::new(AudioGraphCompiler::new()))
        .unwrap();
    AcaciaDataImporter::default().with_graph_compilers(registry)
}

fn request(temp: &TempDir, source: &str) -> ImportExecuteRequest {
    with_asset_dependencies(
        graph_context_with_source(temp, source.as_bytes()),
        &[clip_id()],
    )
}

#[test]
fn authored_audio_graph_imports_as_the_programmatic_runtime_graph() {
    let temp = TempDir::new().unwrap();

    let result = importer()
        .execute(&request(&temp, AUTHORED_AUDIO_GRAPH), &mut ())
        .unwrap_or_else(|error| panic!("authored Audio Graph import failed: {error}"));

    let primary = result.outputs.first().expect("primary graph output");
    assert_eq!(primary.type_name, SourceGraphDefinition::TYPE_NAME);
    assert!(primary.dependencies.contains(&clip_id()));
    let bytes = fs::read(&primary.output_path).unwrap();
    let mut load_context = LoadContext::new(primary.asset_id);
    let loaded = SourceGraphLoader
        .load(&bytes, &mut load_context)
        .unwrap_or_else(|error| panic!("imported Audio Graph failed to load: {error}"));
    let mut programmatic = SourceGraphDefinition::default();
    programmatic
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: clip_id().to_string(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    assert_eq!(loaded, programmatic);

    let view_output = result.outputs.last().expect("baked graph view output");
    assert_eq!(view_output.type_name, "acacia.graphview.graphview");
    let view_bytes = fs::read(&view_output.output_path).unwrap();
    let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
    assert_eq!(view.domain().key(), "acacia.audio");
}

#[test]
fn graph_source_loader_reads_acaciadata() {
    assert_eq!(SourceGraphLoader.extensions(), ["acaciadata"]);
}

#[test]
fn an_audio_graph_the_runtime_refuses_fails_its_import_with_the_reason() {
    let temp = TempDir::new().unwrap();
    let channel_less = AUTHORED_AUDIO_GRAPH.replace("value = 1", "value = 0");

    let error = importer()
        .execute(&request(&temp, &channel_less), &mut ())
        .unwrap_err()
        .to_string();

    assert!(error.contains("audio.source_graph"), "{error}");
}
