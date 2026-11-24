use std::fs;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;
use acacia_graph::{
    GraphAuxiliaryOutput, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler,
    GraphCompilerRegistry, GraphDiagnostic, GraphDocument, descriptor,
};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed_data::TypedDataImporter;
use tempfile::TempDir;

use super::*;

mod sources;

const MINIMAL_GRAPH: &[u8] = include_bytes!("../../../../acacia-graph/tests/fixtures/minimal.acaciadata");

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
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        if self.failure {
            let mut failure = GraphCompileError::new("intentional test failure");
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

/// Publishes the asset it compiles for, and refuses to compile for none.
struct SourceEcho;

impl GraphCompiler for SourceEcho {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("acacia.test").unwrap()
    }

    fn version(&self) -> &'static str {
        "source-echo"
    }

    fn compile(
        &self,
        _graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        let source = context
            .source_asset()
            .ok_or_else(|| GraphCompileError::new("the context names no source asset"))?;
        Ok(GraphCompileOutput::new(
            "acacia.test.echo",
            source.to_string().into_bytes(),
        ))
    }
}

fn compiler_registry(compiler: FakeCompiler) -> GraphCompilerRegistry {
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(compiler)).unwrap();
    registry
}

fn importer_with(compiler: FakeCompiler) -> GraphImporter {
    GraphImporter::new(compiler_registry(compiler))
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

fn import_graph(importer: &GraphImporter, context: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(context.source_path())?;
    let source = AcaciaDataSource::parse(context.source_path(), &text)?;
    importer.execute(context, source)
}

fn analyze_graph(
    importer: &GraphImporter,
    request: &ImportAnalyzeRequest,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let text = fs::read_to_string(request.source_path())?;
    let source = AcaciaDataSource::parse(request.source_path(), &text)?;
    importer.analyze(request, source)
}

#[test]
fn graph_compilers_compile_for_the_asset_being_imported() {
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(SourceEcho)).unwrap();
    let importer = GraphImporter::new(registry);
    let request = acacia_import_test_support::requests::analyze_request(context.source_path(), context.asset_root());
    analyze_graph(&importer, &request).expect("analysis compiles for the analysed asset");
    let result = import_graph(&importer, &context).unwrap();
    assert_eq!(
        fs::read(&result.outputs[0].output_path).unwrap(),
        context.asset_id().to_string().into_bytes()
    );
}

#[test]
fn graph_is_reserved_even_without_a_domain_compiler() {
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let importer = GraphImporter::new(GraphCompilerRegistry::new());

    let error = import_graph(&importer, &context)
        .expect_err("Graph import must fail without a compiler")
        .to_string();
    assert!(error.contains("no Graph compiler is registered"), "{error}");
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}

#[test]
fn graph_compiler_output_is_installed_as_domain_runtime_assets() {
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let importer = importer_with(FakeCompiler {
        version: "fake-1",
        bytes: b"compiled-wgsl",
        failure: false,
        authoring_type: false,
    });

    let result = import_graph(&importer, &context).unwrap();
    assert_eq!(result.outputs.len(), 2);
    assert_eq!(result.outputs[0].type_name, "acacia.shader.shader");
    assert_eq!(fs::read(&result.outputs[0].output_path).unwrap(), b"compiled-wgsl");
    assert_eq!(result.outputs[1].type_name, "ShaderReflection");
    assert_eq!(
        result.outputs[1].subasset.as_deref(),
        Some("graph/reflection.shader-reflection")
    );
    assert_eq!(fs::read(&result.outputs[1].output_path).unwrap(), b"reflection");
}

#[test]
fn graph_action_variant_includes_selected_domain_compiler_version() {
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

    let request = acacia_import_test_support::requests::analyze_request(source.to_string_lossy(), context.asset_root());
    let one_analysis = analyze_graph(&one, &request).unwrap();
    let two_analysis = analyze_graph(&two, &request).unwrap();
    let one_salt = one_analysis.action_variant();
    let two_salt = two_analysis.action_variant();
    assert!(one_salt.contains("domain:acacia.test"));
    assert!(one_salt.contains("compiler:fake-1"));
    assert!(!one_salt.contains("graph-view:"));
    assert_ne!(one_salt, two_salt);
}

#[test]
fn failed_recompile_preserves_the_exact_last_good_primary_artifact() {
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let good = importer_with(FakeCompiler {
        version: "good",
        bytes: b"last-good",
        failure: false,
        authoring_type: false,
    });
    let result = import_graph(&good, &context).unwrap();
    let primary_path = result.outputs[0].output_path.clone();

    let failing = importer_with(FakeCompiler {
        version: "bad",
        bytes: b"must-not-land",
        failure: true,
        authoring_type: false,
    });
    let error = import_graph(&failing, &context)
        .expect_err("fake compiler must fail")
        .to_string();
    assert!(error.contains("intentional test failure"));
    assert_eq!(fs::read(primary_path).unwrap(), b"last-good");
}

#[test]
fn compiler_cannot_publish_graph_as_a_runtime_type() {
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

    let error = import_graph(&importer, &context)
        .expect_err("Graph runtime type must be rejected")
        .to_string();
    assert!(error.contains("authoring-only runtime type 'Graph'"), "{error}");
    assert_eq!(fs::read(primary_path).unwrap(), b"existing");
}

#[test]
fn wrong_graph_schema_never_falls_through_to_copy() {
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let invalid = String::from_utf8(MINIMAL_GRAPH.to_vec())
        .unwrap()
        .replace(acacia_graph::GRAPH_SCHEMA, "vendor.graph");
    fs::write(context.source_path(), invalid).unwrap();
    let importer = GraphImporter::new(GraphCompilerRegistry::new());

    let error = import_graph(&importer, &context)
        .expect_err("wrong Graph schema must fail")
        .to_string();
    assert!(
        error.contains(&format!("schema must be '{}'", acacia_graph::GRAPH_SCHEMA)),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id())).exists());
}
