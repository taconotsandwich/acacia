// An authored Audio Graph through the importer: the document on disk bakes to
// the asset the runtime loads, equal to the programmatic graph.

use std::fs;
use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_audio::{AudioSourceGraphDefinition, GraphPin, SourceGraphNodeKind};
use acacia_audio_device::source_graph::SourceGraphLoader;
use acacia_audio_source_graph::authoring::AudioGraphCompiler;
use acacia_core::{Asset, AssetId};
use acacia_graph::GraphCompilerRegistry;
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;
use acacia_loader::{AssetLoader, LoadContext};
use tempfile::TempDir;

fn authored_audio_graph() -> String {
    format!(
        r#"type = "Graph"
schema = "{graph_schema}"
format_version = {graph_version}
graph_id = "11111111-1111-4111-8111-111111111111"
domain = "acacia.audio"
domain_version = {domain_version}

[[nodes]]
id = "22222222-2222-4222-8222-222222222222"
kind = "acacia.audio.node.clip"
kind_version = {node_version}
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
kind_version = {node_version}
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
"#,
        graph_schema = acacia_graph::GRAPH_SCHEMA,
        graph_version = acacia_graph::GRAPH_FORMAT_VERSION,
        node_version = acacia_graph::BUILTIN_NODE_KIND_VERSION,
        domain_version = acacia_audio_source_graph::authoring::AUDIO_GRAPH_DOMAIN_VERSION
    )
}

fn clip_id() -> AssetId {
    "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".parse().unwrap()
}

fn importer() -> acacia_graph_import::GraphImporter {
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(AudioGraphCompiler::new())).unwrap();
    acacia_graph_import::GraphImporter::new(registry)
}

fn graph_context_with_source(temp: &TempDir, bytes: &[u8]) -> ImportExecuteRequest {
    let source = temp.path().join("material.acaciadata");
    fs::write(&source, bytes).unwrap();
    acacia_import_test_support::requests::execute_request(
        AssetId::from_stable_name("asset://test/material"),
        source.to_string_lossy(),
        temp.path().join("cache").to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

fn request(temp: &TempDir, source: &str) -> ImportExecuteRequest {
    let request = graph_context_with_source(temp, source.as_bytes());
    let dependencies = vec![acacia_asset::ImportAssetDependency::new(clip_id(), None, Vec::new()).unwrap()];
    let identity = acacia_asset::ImportActionIdentity::new(
        request.identity().primary().clone(),
        request.source_inputs().to_vec(),
        dependencies,
        request.settings().clone(),
        request.target().clone(),
        request.importer().clone(),
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        request.source_path(),
        request.output_dir(),
        request.asset_root(),
    )
    .unwrap()
}

fn import_graph(
    importer: &acacia_graph_import::GraphImporter,
    context: &ImportExecuteRequest,
) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(context.source_path())?;
    let source = AcaciaDataSource::parse(context.source_path(), &text)?;
    importer.execute(context, source)
}

#[test]
fn authored_audio_graph_imports_as_the_programmatic_runtime_graph() {
    let temp = TempDir::new().unwrap();

    let result = import_graph(&importer(), &request(&temp, &authored_audio_graph()))
        .unwrap_or_else(|error| panic!("authored Audio Graph import failed: {error}"));

    let primary = result.outputs.first().expect("primary graph output");
    assert_eq!(primary.type_name, AudioSourceGraphDefinition::TYPE_NAME);
    assert!(primary.dependencies.contains(&clip_id()));
    let bytes = fs::read(&primary.output_path).unwrap();
    let mut load_context = LoadContext::new(primary.asset_id);
    let loaded = SourceGraphLoader
        .load(&bytes, &mut load_context)
        .unwrap_or_else(|error| panic!("imported Audio Graph failed to load: {error}"));
    let mut programmatic = AudioSourceGraphDefinition::default();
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
    let channel_less = authored_audio_graph().replace("value = 1", "value = 0");

    let error = import_graph(&importer(), &request(&temp, &channel_less))
        .unwrap_err()
        .to_string();

    assert!(error.contains("audio.source_graph"), "{error}");
}
