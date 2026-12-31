use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{
    GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompileError, GraphCompileOutput,
    GraphCompiler, GraphCompilerRegistry, GraphCompilerRegistryError, GraphSourceDocument, GraphTargetProfile,
    descriptor,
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
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        let dependency = AssetId::from_stable_name("asset://test/dependency");
        context.resolve_asset(dependency, None).unwrap();
        Ok(GraphCompileOutput::new("CompiledTestGraph", b"compiled".to_vec()))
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
    let output = Compiler.compile(graph.graph(), &mut context).expect("fake compile");
    let (dependencies, diagnostics) = context.finish();

    assert_eq!(output.type_name, "CompiledTestGraph");
    assert_eq!(output.bytes, b"compiled");
    assert_eq!(dependencies.len(), 1);
    assert!(diagnostics.is_empty());
}

struct SourceResolver {
    asset: AssetId,
    source: acacia_graph::GraphDocument,
}

impl GraphAssetResolver for SourceResolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&acacia_graph::DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }

    fn graph(&mut self, asset: AssetId) -> Result<acacia_graph::GraphDocument, GraphAssetResolveError> {
        if asset == self.asset {
            Ok(self.source.clone())
        } else {
            Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "unknown".to_string(),
            })
        }
    }
}

#[test]
fn compile_context_reads_graph_sources_and_records_them_as_dependencies() {
    let source = GraphSourceDocument::parse(MINIMAL).unwrap().into_graph();
    let asset = AssetId::from_stable_name("asset://test/subgraph");
    let missing = AssetId::from_stable_name("asset://test/missing");
    let mut resolver = SourceResolver {
        asset,
        source: source.clone(),
    };
    let target = GraphTargetProfile::default();
    let mut context = GraphCompileContext::new(&target, &mut resolver);

    assert_eq!(context.graph(asset).unwrap(), source);
    assert!(matches!(
        context.graph(missing),
        Err(GraphAssetResolveError::Unresolved { asset, .. }) if asset == missing
    ));
    let (dependencies, diagnostics) = context.finish();

    assert_eq!(dependencies, vec![asset]);
    assert!(diagnostics.is_empty());
}

#[test]
fn a_resolver_without_graph_sources_refuses_them_and_records_nothing() {
    let asset = AssetId::from_stable_name("asset://test/subgraph");
    let mut resolver = Resolver;
    let target = GraphTargetProfile::default();
    let mut context = GraphCompileContext::new(&target, &mut resolver);

    assert!(matches!(
        context.graph(asset),
        Err(GraphAssetResolveError::Unresolved { asset: refused, .. }) if refused == asset
    ));
    assert!(context.finish().0.is_empty());
}
