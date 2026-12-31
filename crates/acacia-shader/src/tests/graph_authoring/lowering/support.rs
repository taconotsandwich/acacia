use acacia_core::AssetId;
use acacia_core::PortDirection;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphDocument, GraphEdge,
    GraphEndpoint, GraphId, GraphNode, GraphTargetProfile, descriptor,
};

use super::{LoweredGraph, lower};
use crate::graph_authoring::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain, shader_graph_node_kinds,
};
use crate::graph_compiler::{CompiledGraph, compile_graph};

pub(super) fn node(key: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

struct Resolver;

impl GraphAssetResolver for Resolver {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

pub(super) fn document() -> GraphDocument {
    GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION)
}

pub(super) fn connect(graph: &mut GraphDocument, source: &GraphNode, from: usize, target: &GraphNode, to: usize) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: source.id,
            port: Some(source.ports[from].id),
        },
        to: GraphEndpoint {
            node: target.id,
            port: Some(target.ports[to].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

pub(super) fn lower_graph(graph: &GraphDocument) -> Result<LoweredGraph, acacia_graph::GraphCompileError> {
    let target = GraphTargetProfile::default();
    let mut resolver = Resolver;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    lower(graph, &mut context)
}

pub(super) fn ir_id(lowered: &LoweredGraph, node: &GraphNode) -> u32 {
    lowered
        .source_node_by_ir
        .iter()
        .find_map(|(ir, source)| (*source == node.id).then_some(*ir))
        .unwrap()
}

pub(super) fn compile(lowered: &LoweredGraph) -> CompiledGraph {
    compile_graph(&lowered.ir, &Default::default()).expect("Shader Graph WGSL validates")
}

/// `compiled`'s provider behind the engine sources it is composed with,
/// parsed and validated.
pub(super) fn composed_module(compiled: &CompiledGraph) -> (naga::Module, naga::valid::ModuleInfo) {
    let source = compiled.compose(&Default::default()).expect("provider composes");
    let module = naga::front::wgsl::parse_str(&source).unwrap();
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap();
    (module, info)
}

/// The surface function the passes call, in `module`.
pub(super) fn surface_function<'m>(
    module: &'m naga::Module,
    compiled: &CompiledGraph,
) -> (naga::Handle<naga::Function>, &'m naga::Function) {
    let name = compiled.master.surface_function();
    module
        .functions
        .iter()
        .find(|(_, function)| function.name.as_deref() == Some(name))
        .expect("surface function")
}

pub(super) fn assert_type(compiled: &CompiledGraph, symbol: &str, width: u32) {
    let declaration = format!("    let {symbol} = ");
    let mut source = String::new();
    for line in compiled.wgsl.lines() {
        source.push_str(line);
        source.push('\n');
        if line.starts_with(&declaration) {
            source.push_str(&format!("    var type_probe = {symbol};\n"));
        }
    }
    let probed = CompiledGraph {
        wgsl: source,
        ..compiled.clone()
    };
    let (module, _) = composed_module(&probed);
    let (_, function) = surface_function(&module, &probed);
    let (_, probe) = function
        .local_variables
        .iter()
        .find(|(_, local)| local.name.as_deref() == Some("type_probe"))
        .expect("typed result probe");
    let scalar = naga::Scalar {
        kind: naga::ScalarKind::Float,
        width: 4,
    };
    let expected = match width {
        1 => naga::TypeInner::Scalar(scalar),
        2 => naga::TypeInner::Vector {
            size: naga::VectorSize::Bi,
            scalar,
        },
        3 => naga::TypeInner::Vector {
            size: naga::VectorSize::Tri,
            scalar,
        },
        4 => naga::TypeInner::Vector {
            size: naga::VectorSize::Quad,
            scalar,
        },
        _ => unreachable!(),
    };
    assert_eq!(module.types[probe.ty].inner, expected, "{symbol}");
}

pub(super) fn graph_with(candidate: &GraphNode) -> GraphDocument {
    let mut graph = document();
    let output = node(Keys::NODE_OUTPUT_UNLIT);
    let index = candidate
        .ports
        .iter()
        .position(|port| port.direction == PortDirection::Output)
        .unwrap();
    connect(&mut graph, candidate, index, &output, 1);
    graph.nodes = vec![candidate.clone(), output];
    graph
}
