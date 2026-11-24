use super::*;
use crate::acaciadata_importer::AcaciaDataImporter;
use acacia_graph::{
    GraphAuxiliaryOutput, GraphCompiler, GraphDiagnostic, GraphDocument, descriptor,
};
use std::sync::Arc;
use tempfile::TempDir;

#[cfg(feature = "acacia-audio")]
mod audio;

const MINIMAL_GRAPH: &[u8] =
    include_bytes!("../../../../acacia-graph/tests/fixtures/minimal.acaciadata");

#[cfg(all(feature = "acacia-graph", feature = "acacia-animation3d"))]
const AUTHORED_ANIMATION_GRAPH: &[u8] = br#"type = "Graph"
schema = "acacia.graph.v1"
format_version = 1
graph_id = "11111111-1111-4111-8111-111111111111"
domain = "acacia.animation3d"
domain_version = 1

[settings."acacia.animation3d.property.skeleton"]
kind = "asset"

[settings."acacia.animation3d.property.skeleton".value]
asset = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"

[[nodes]]
id = "22222222-2222-4222-8222-222222222222"
kind = "acacia.animation3d.node.play_clip"
kind_version = 1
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
kind_version = 1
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
"#;

struct FakeCompiler {
    version: &'static str,
    bytes: &'static [u8],
    failure: bool,
    authoring_type: bool,
}

impl GraphCompiler for FakeCompiler {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("acacia.test").unwrap()
    }

    fn version(&self) -> &'static str {
        self.version
    }

    fn compile(
        &self,
        _graph: &GraphDocument,
        _context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        if self.failure {
            let mut failure = GraphCompileFailure::new("intentional test failure");
            failure.diagnostics.push(GraphDiagnostic::error(
                "test.failure",
                "the previous artifact must survive",
            ));
            return Err(failure);
        }
        let mut output = GraphCompileOutput::new(
            if self.authoring_type {
                "Graph"
            } else {
                "acacia.shader.shader"
            },
            self.bytes.to_vec(),
        );
        output.auxiliary_outputs.push(GraphAuxiliaryOutput {
            name: "reflection.shader-reflection".to_owned(),
            type_name: "ShaderReflection".to_owned(),
            bytes: b"reflection".to_vec(),
        });
        Ok(output)
    }
}

fn compiler_registry(compiler: FakeCompiler) -> GraphCompilerRegistry {
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(compiler)).unwrap();
    registry
}

fn importer_with(compiler: FakeCompiler) -> AcaciaDataImporter {
    AcaciaDataImporter::test_default().with_graph_compilers(compiler_registry(compiler))
}

#[cfg(all(feature = "acacia-graph", feature = "acacia-animation3d"))]
fn importer_with_animation_graph_compiler() -> AcaciaDataImporter {
    let mut registry = GraphCompilerRegistry::new();
    registry
        .register(Arc::new(
            acacia_animation3d::graph::authoring::AnimationGraphCompiler::new(),
        ))
        .unwrap();
    AcaciaDataImporter::test_default().with_graph_compilers(registry)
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

fn graph_context(temp: &TempDir) -> ImportExecuteRequest {
    graph_context_with_source(temp, MINIMAL_GRAPH)
}

#[cfg(any(feature = "acacia-animation3d", feature = "acacia-audio"))]
fn with_asset_dependencies(
    request: ImportExecuteRequest,
    asset_ids: &[AssetId],
) -> ImportExecuteRequest {
    let dependencies = asset_ids
        .iter()
        .map(|asset_id| {
            acacia_asset::ImportAssetDependency::new(*asset_id, None, Vec::new()).unwrap()
        })
        .collect();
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

#[test]
fn graph_is_reserved_even_without_a_domain_compiler() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let importer = AcaciaDataImporter::test_default();

    let error = importer
        .execute(&context, &mut ())
        .expect_err("Graph import must fail without a compiler")
        .to_string();
    assert!(error.contains("no Graph compiler is registered"), "{error}");
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}

#[test]
fn graph_compiler_output_is_installed_as_domain_runtime_assets() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let importer = importer_with(FakeCompiler {
        version: "fake-1",
        bytes: b"compiled-wgsl",
        failure: false,
        authoring_type: false,
    });

    let result = importer.execute(&context, &mut ()).unwrap();
    assert_eq!(result.outputs.len(), 3);
    assert_eq!(result.outputs[0].type_name, "acacia.shader.shader");
    assert_eq!(
        fs::read(&result.outputs[0].output_path).unwrap(),
        b"compiled-wgsl"
    );
    assert_eq!(result.outputs[1].type_name, "ShaderReflection");
    assert_eq!(
        result.outputs[1].subasset.as_deref(),
        Some("graph/reflection.shader-reflection")
    );
    assert_eq!(
        fs::read(&result.outputs[1].output_path).unwrap(),
        b"reflection"
    );
    assert_eq!(result.outputs[2].type_name, "acacia.graphview.graphview");
    assert_eq!(
        result.outputs[2].subasset.as_deref(),
        Some("graph/view.acaciadata")
    );
    let view_bytes = fs::read(&result.outputs[2].output_path).unwrap();
    let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
    assert_eq!(view.domain().key(), "acacia.test");
}

#[cfg(all(feature = "acacia-graph", feature = "acacia-animation3d"))]
#[test]
fn authored_animation_graph_imports_as_a_loadable_runtime_graph() {
    use acacia_asset::Importer;
    use acacia_loader::{AssetLoader, LoadContext};

    let skeleton_id = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        .parse::<AssetId>()
        .unwrap();
    let clip_id = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
        .parse::<AssetId>()
        .unwrap();
    let temp = TempDir::new().unwrap();
    let context = with_asset_dependencies(
        graph_context_with_source(&temp, AUTHORED_ANIMATION_GRAPH),
        &[skeleton_id, clip_id],
    );
    let importer = importer_with_animation_graph_compiler();

    let result = importer
        .execute(&context, &mut ())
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
    assert_eq!(
        view_output.subasset.as_deref(),
        Some("graph/view.acaciadata")
    );
    let view_bytes = fs::read(&view_output.output_path).unwrap();
    let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
    assert_eq!(view.domain().key(), "acacia.animation3d");
}

#[test]
fn graph_action_variant_includes_selected_domain_compiler_version() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let source = Path::new(context.source_path());
    let one = importer_with(FakeCompiler {
        version: "fake-1",
        bytes: b"one",
        failure: false,
        authoring_type: false,
    });
    let two = importer_with(FakeCompiler {
        version: "fake-2",
        bytes: b"two",
        failure: false,
        authoring_type: false,
    });

    let request = acacia_import_test_support::requests::analyze_request(
        source.to_string_lossy(),
        context.asset_root(),
    );
    let one_analysis = one.analyze(&request).unwrap();
    let two_analysis = two.analyze(&request).unwrap();
    let one_salt = one_analysis.action_variant();
    let two_salt = two_analysis.action_variant();
    assert!(one_salt.contains("domain:acacia.test"));
    assert!(one_salt.contains("compiler:fake-1"));
    assert_ne!(one_salt, two_salt);
}

#[test]
fn failed_recompile_preserves_the_exact_last_good_primary_artifact() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let good = importer_with(FakeCompiler {
        version: "good",
        bytes: b"last-good",
        failure: false,
        authoring_type: false,
    });
    let result = good.execute(&context, &mut ()).unwrap();
    let primary_path = result.outputs[0].output_path.clone();

    let failing = importer_with(FakeCompiler {
        version: "bad",
        bytes: b"must-not-land",
        failure: true,
        authoring_type: false,
    });
    let error = failing
        .execute(&context, &mut ())
        .expect_err("fake compiler must fail")
        .to_string();
    assert!(error.contains("intentional test failure"));
    assert_eq!(fs::read(primary_path).unwrap(), b"last-good");
}

#[test]
fn compiler_cannot_publish_graph_as_a_runtime_type() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let primary_path = context.output_path(context.asset_id());
    fs::create_dir_all(Path::new(&primary_path).parent().unwrap()).unwrap();
    fs::write(&primary_path, b"existing").unwrap();
    let importer = importer_with(FakeCompiler {
        version: "invalid",
        bytes: b"authored-topology",
        failure: false,
        authoring_type: true,
    });

    let error = importer
        .execute(&context, &mut ())
        .expect_err("Graph runtime type must be rejected")
        .to_string();
    assert!(
        error.contains("authoring-only runtime type 'Graph'"),
        "{error}"
    );
    assert_eq!(fs::read(primary_path).unwrap(), b"existing");
}

#[test]
fn wrong_graph_schema_never_falls_through_to_copy() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let invalid = String::from_utf8(MINIMAL_GRAPH.to_vec())
        .unwrap()
        .replace("acacia.graph.v1", &format!("acacia.graph.v{}", u32::MAX));
    fs::write(context.source_path(), invalid).unwrap();
    let importer = AcaciaDataImporter::test_default();

    let error = importer
        .execute(&context, &mut ())
        .expect_err("wrong Graph schema must fail")
        .to_string();
    assert!(
        error.contains("schema must be 'acacia.graph.v1'"),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}
