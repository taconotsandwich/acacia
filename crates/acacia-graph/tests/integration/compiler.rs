use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{
    GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompileFailure,
    GraphCompileOutput, GraphCompiler, GraphCompilerRegistry, GraphCompilerRegistryError,
    GraphSourceDocument, GraphTargetProfile, descriptor,
};

const MINIMAL: &[u8] = include_bytes!("../fixtures/minimal.acaciadata");

struct Resolver;

impl GraphAssetResolver for Resolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&acacia_graph::DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

struct Compiler;

impl GraphCompiler for Compiler {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("acacia.test").unwrap()
    }

    fn version(&self) -> &'static str {
        "test-1"
    }

    fn compile(
        &self,
        _graph: &acacia_graph::GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        let dependency = AssetId::from_stable_name("asset://test/dependency");
        context.resolve_asset(dependency, None).unwrap();
        Ok(GraphCompileOutput::new(
            "CompiledTestGraph",
            b"compiled".to_vec(),
        ))
    }
}

#[test]
fn compiler_registry_uses_canonical_domain_and_rejects_conflicts() {
    let mut registry = GraphCompilerRegistry::new();
    registry.register(Arc::new(Compiler)).unwrap();
    let domain = descriptor("acacia.test").unwrap();
    assert_eq!(registry.get(&domain.key).unwrap().version(), "test-1");
    assert!(matches!(
        registry.register(Arc::new(Compiler)),
        Err(GraphCompilerRegistryError::Conflict(_))
    ));
}

#[test]
fn compile_context_collects_resolved_dependencies_outside_runtime() {
    let graph = GraphSourceDocument::parse(MINIMAL).unwrap();
    let mut resolver = Resolver;
    let target = GraphTargetProfile {
        name: "desktop".to_string(),
        ..Default::default()
    };
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = Compiler
        .compile(graph.graph(), &mut context)
        .expect("fake compile");
    let (dependencies, diagnostics) = context.finish();

    assert_eq!(output.type_name, "CompiledTestGraph");
    assert_eq!(output.bytes, b"compiled");
    assert_eq!(dependencies.len(), 1);
    assert!(diagnostics.is_empty());
}
