use std::fs;
use std::sync::Arc;

use acacia_asset::{
    AssetRegistryError, ImportActionIdentity, ImportAssetDependency, ImportExecuteRequest, ImportResult,
};
use acacia_core::AssetId;
use acacia_graph::GraphCompilerRegistry;
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;
use acacia_loader::{AssetLoader, LoadContext};
use tempfile::TempDir;

fn authored_animation_graph() -> String {
    format!(
        r#"type = "Graph"
schema = "{graph_schema}"
format_version = {graph_version}
graph_id = "11111111-1111-4111-8111-111111111111"
domain = "acacia.animation3d"
domain_version = {domain_version}

[settings."acacia.animation3d.property.skeleton"]
kind = "asset"

[settings."acacia.animation3d.property.skeleton".value]
asset = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"

[[nodes]]
id = "22222222-2222-4222-8222-222222222222"
kind = "acacia.animation3d.node.play_clip"
kind_version = {node_version}
position = [10.0, 20.0]

[nodes.properties."acacia.animation3d.property.clip"]
kind = "asset"

[nodes.properties."acacia.animation3d.property.clip".value]
asset = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"

[[nodes.ports]]
id = "33333333-3333-4333-8333-333333333333"
definition = "acacia.animation3d.port.play_clip.pose"
direction = "output"
data_type = "acacia.animation3d.type.pose"
capacity = "multi"
order = 0

[[nodes]]
id = "44444444-4444-4444-8444-444444444444"
kind = "acacia.animation3d.node.output"
kind_version = {node_version}
position = [300.0, 20.0]

[[nodes.ports]]
id = "55555555-5555-4555-8555-555555555555"
definition = "acacia.animation3d.port.output.input"
direction = "input"
data_type = "acacia.animation3d.type.pose"
capacity = "single"
order = 0

[[edges]]
id = "66666666-6666-4666-8666-666666666666"
kind = "acacia.animation3d.edge.pose"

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
        domain_version = acacia_animation3d::graph::authoring::ANIMATION_GRAPH_DOMAIN_VERSION
    )
}

fn importer_with_animation_graph_compiler() -> acacia_graph_import::GraphImporter {
    let mut registry = GraphCompilerRegistry::new();
    registry
        .register(Arc::new(
            acacia_animation3d::graph::authoring::AnimationGraphCompiler::new(),
        ))
        .unwrap();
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

fn with_asset_dependencies(request: ImportExecuteRequest, asset_ids: &[AssetId]) -> ImportExecuteRequest {
    let dependencies = asset_ids
        .iter()
        .map(|asset_id| ImportAssetDependency::new(*asset_id, None, Vec::new()).unwrap())
        .collect();
    let identity = ImportActionIdentity::new(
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
fn authored_animation_graph_imports_as_a_loadable_runtime_graph() {
    let skeleton_id = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".parse::<AssetId>().unwrap();
    let clip_id = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".parse::<AssetId>().unwrap();
    let temp = TempDir::new().unwrap();
    let context = with_asset_dependencies(
        graph_context_with_source(&temp, authored_animation_graph().as_bytes()),
        &[skeleton_id, clip_id],
    );
    let importer = importer_with_animation_graph_compiler();

    let result = import_graph(&importer, &context)
        .unwrap_or_else(|error| panic!("authored Animation Graph import failed: {error}"));
    let primary = result.outputs.first().expect("primary graph output");
    assert_eq!(primary.type_name, "acacia.animation3d.animationgraph");
    assert!(primary.dependencies.contains(&clip_id));

    let bytes = fs::read(&primary.output_path).unwrap();
    let loader = acacia_animation3d::graph::descriptor::AnimationGraphLoader;
    let mut load_context = LoadContext::new(primary.asset_id);
    let graph = loader
        .load(&bytes, &mut load_context)
        .unwrap_or_else(|error| panic!("imported Animation Graph failed to load: {error}"));
    assert_eq!(graph.skeleton_id, skeleton_id);
    assert!(graph.clip_references.contains(&clip_id));

    let view_output = result.outputs.last().expect("baked graph view output");
    assert_eq!(view_output.type_name, "acacia.graphview.graphview");
    assert_eq!(view_output.subasset.as_deref(), Some("graph/view.acaciadata"));
    let view_bytes = fs::read(&view_output.output_path).unwrap();
    let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
    assert_eq!(view.domain().key(), "acacia.animation3d");
}
