use super::*;
use crate::acaciadata_importer::AcaciaDataImporter;
use acacia_graph::{descriptor, GraphCompiler, GraphDiagnostic};
use acacia_graph::{GraphAuxiliaryOutput, GraphDocument};
use std::sync::Arc;
use tempfile::TempDir;

const MINIMAL_GRAPH: &[u8] =
    include_bytes!("../../../acacia-graph/tests/fixtures/minimal.acaciadata");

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
                "Shader"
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
    AcaciaDataImporter::default().with_graph_compilers(compiler_registry(compiler))
}

fn graph_context(temp: &TempDir) -> ImportExecuteRequest {
    let source = temp.path().join("material.acaciadata");
    fs::write(&source, MINIMAL_GRAPH).unwrap();
    crate::test_support::execute_request(
        AssetId::from_stable_name("asset://test/material"),
        source.to_string_lossy(),
        temp.path().join("cache").to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    )
}

#[test]
fn graph_is_reserved_even_without_a_domain_compiler() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let mut context = graph_context(&temp);
    let importer = AcaciaDataImporter::default();

    let error = importer
        .execute(&mut context)
        .err()
        .expect("Graph import must fail without a compiler")
        .to_string();
    assert!(error.contains("no Graph compiler is registered"), "{error}");
    assert!(!Path::new(&context.output_path(context.asset_id)).exists());
}

#[test]
fn graph_compiler_output_is_installed_as_domain_runtime_assets() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let mut context = graph_context(&temp);
    let importer = importer_with(FakeCompiler {
        version: "fake-1",
        bytes: b"compiled-wgsl",
        failure: false,
        authoring_type: false,
    });

    let result = importer.execute(&mut context).unwrap();
    assert_eq!(result.outputs.len(), 3);
    assert_eq!(result.outputs[0].type_name, "Shader");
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
    assert_eq!(result.outputs[2].type_name, "GraphView");
    assert_eq!(
        result.outputs[2].subasset.as_deref(),
        Some("graph/view.acgv")
    );
    let view_bytes = fs::read(&result.outputs[2].output_path).unwrap();
    let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
    assert_eq!(view.domain().key(), "acacia.test");
}

#[test]
fn graph_fingerprint_includes_selected_domain_compiler_version() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let context = graph_context(&temp);
    let source = Path::new(&context.source_path);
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

    let request =
        crate::test_support::analyze_request(source.to_string_lossy(), &context.asset_dir);
    let one_analysis = one.analyze(&request).unwrap();
    let two_analysis = two.analyze(&request).unwrap();
    let one_salt = one_analysis.identity_salt();
    let two_salt = two_analysis.identity_salt();
    assert!(one_salt.contains("domain:acacia.test"));
    assert!(one_salt.contains("compiler:fake-1"));
    assert_ne!(one_salt, two_salt);
}

#[test]
fn failed_recompile_preserves_the_exact_last_good_primary_artifact() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let mut context = graph_context(&temp);
    let good = importer_with(FakeCompiler {
        version: "good",
        bytes: b"last-good",
        failure: false,
        authoring_type: false,
    });
    let result = good.execute(&mut context).unwrap();
    let primary_path = result.outputs[0].output_path.clone();

    let failing = importer_with(FakeCompiler {
        version: "bad",
        bytes: b"must-not-land",
        failure: true,
        authoring_type: false,
    });
    let error = failing
        .execute(&mut context)
        .err()
        .expect("fake compiler must fail")
        .to_string();
    assert!(error.contains("intentional test failure"));
    assert_eq!(fs::read(primary_path).unwrap(), b"last-good");
}

#[test]
fn compiler_cannot_publish_graph_as_a_runtime_type() {
    use acacia_asset::Importer;
    let temp = TempDir::new().unwrap();
    let mut context = graph_context(&temp);
    let primary_path = context.output_path(context.asset_id);
    fs::create_dir_all(Path::new(&primary_path).parent().unwrap()).unwrap();
    fs::write(&primary_path, b"existing").unwrap();
    let importer = importer_with(FakeCompiler {
        version: "invalid",
        bytes: b"authored-topology",
        failure: false,
        authoring_type: true,
    });

    let error = importer
        .execute(&mut context)
        .err()
        .expect("Graph runtime type must be rejected")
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
    let mut context = graph_context(&temp);
    let invalid = String::from_utf8(MINIMAL_GRAPH.to_vec())
        .unwrap()
        .replace("acacia.graph.v1", "acacia.graph.v999");
    fs::write(&context.source_path, invalid).unwrap();
    let importer = AcaciaDataImporter::default();

    let error = importer
        .execute(&mut context)
        .err()
        .expect("wrong Graph schema must fail")
        .to_string();
    assert!(
        error.contains("schema must be 'acacia.graph.v1'"),
        "{error}"
    );
    assert!(!Path::new(&context.output_path(context.asset_id)).exists());
}
