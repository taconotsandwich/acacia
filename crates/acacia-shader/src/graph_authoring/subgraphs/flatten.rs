//! Reads the subgraphs a Shader Graph uses, then inlines them so lowering
//! sees one graph. Reading goes through the compile context once, before
//! anything is inlined, so inlining is a pure function of what was read.

use std::borrow::Cow;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_graph::{
    GraphCompileContext, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, GraphNode, GraphValue,
    validate_core,
};

use super::inline::{Instance, inline};
use super::origins::{Origins, onto_node};
use super::{read_interface, shader_graph_is_subgraph};
use crate::graph_authoring::lowering::nodes::property;
use crate::graph_authoring::{SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain};

/// The source of every subgraph a graph uses, directly or through other
/// subgraphs, or why it could not be read.
pub(in crate::graph_authoring) struct SubgraphSources(HashMap<AssetId, Result<GraphDocument, String>>);

/// Reads, through `context`, every subgraph `graph` uses. The asset
/// `context` compiles into is never read: a graph using it uses itself.
pub(in crate::graph_authoring) fn load_subgraphs(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> SubgraphSources {
    let mut sources = HashMap::new();
    let mut pending = used_subgraphs(graph);
    while let Some(asset) = pending.pop() {
        if context.source_asset() == Some(asset) || sources.contains_key(&asset) {
            continue;
        }
        let source = context.graph(asset).map_err(|error| error.to_string());
        if let Ok(body) = &source {
            pending.extend(used_subgraphs(body));
        }
        sources.insert(asset, source);
    }
    SubgraphSources(sources)
}

/// A graph with every Subgraph node inlined, and the Subgraph node each
/// inlined element stands for.
pub(in crate::graph_authoring) struct FlatGraph<'g> {
    pub(in crate::graph_authoring) graph: Cow<'g, GraphDocument>,
    pub(in crate::graph_authoring) origins: Origins,
}

/// Inlines every Subgraph node in `graph`, and in the subgraphs they use.
/// `source_asset` is the asset `graph` compiles into, which no subgraph it
/// uses may use.
pub(in crate::graph_authoring) fn flatten<'g>(
    graph: &'g GraphDocument,
    sources: &SubgraphSources,
    source_asset: Option<AssetId>,
) -> Result<FlatGraph<'g>, GraphDiagnostics> {
    let mut stack = source_asset.into_iter().collect();
    flatten_with(graph, sources, &mut stack)
}

/// `stack` holds the subgraphs being inlined around `graph`, outermost
/// first; using any of them again is a cycle.
fn flatten_with<'g>(
    graph: &'g GraphDocument,
    sources: &SubgraphSources,
    stack: &mut Vec<AssetId>,
) -> Result<FlatGraph<'g>, GraphDiagnostics> {
    let mut instances = graph
        .nodes
        .iter()
        .filter(|node| node.kind.key.as_str() == Keys::NODE_SUBGRAPH)
        .collect::<Vec<_>>();
    if instances.is_empty() {
        return Ok(FlatGraph {
            graph: Cow::Borrowed(graph),
            origins: Origins::default(),
        });
    }
    instances.sort_by_key(|node| node.id);

    let mut flat = graph.clone();
    let mut origins = Origins::default();
    let mut diagnostics = GraphDiagnostics::new();
    for node in instances {
        match instantiate(node, sources, stack) {
            Ok(instance) => inline(&mut flat, node, &instance, &mut origins, &mut diagnostics),
            Err(errors) => diagnostics.extend(errors),
        }
    }
    if diagnostics.has_errors() {
        return Err(diagnostics);
    }
    Ok(FlatGraph {
        graph: Cow::Owned(flat),
        origins,
    })
}

/// The flattened body and interface of the subgraph the Subgraph node
/// `node` uses, or what is wrong with it, on `node`.
fn instantiate<'s>(
    node: &GraphNode,
    sources: &'s SubgraphSources,
    stack: &mut Vec<AssetId>,
) -> Result<Instance<'s>, GraphDiagnostics> {
    let error = |code: &str, message: String| {
        onto_node(
            [GraphDiagnostic::error(code, message).with_element(GraphElementId::Node(node.id))],
            node.id,
            "",
        )
    };
    let Some(asset) = used_subgraph(node) else {
        let mut diagnostics = GraphDiagnostics::new();
        diagnostics.push(
            GraphDiagnostic::error(
                "shader.subgraph_asset",
                "a Subgraph node names the Shader Subgraph asset it uses",
            )
            .with_element(GraphElementId::Node(node.id))
            .with_property(
                acacia_graph::descriptor(Keys::PROPERTY_SUBGRAPH).expect("static Shader Graph property key is valid"),
            ),
        );
        return Err(diagnostics);
    };
    if stack.contains(&asset) {
        return Err(error("shader.subgraph_cycle", format!("subgraph {asset} uses itself")));
    }
    let body = match sources.0.get(&asset) {
        Some(Ok(body)) => body,
        Some(Err(message)) => {
            return Err(error(
                "shader.subgraph_unresolved",
                format!("subgraph {asset} could not be read: {message}"),
            ));
        }
        None => {
            return Err(error(
                "shader.subgraph_unresolved",
                format!("subgraph {asset} was not read"),
            ));
        }
    };
    if body.domain != shader_graph_domain()
        || body.domain_version != SHADER_GRAPH_DOMAIN_VERSION
        || !shader_graph_is_subgraph(body)
    {
        return Err(error(
            "shader.subgraph_invalid",
            format!("asset {asset} is not a Shader Subgraph"),
        ));
    }

    let context = format!("in subgraph {asset}: ");
    let core = validate_core(body);
    if core.has_errors() {
        return Err(onto_node(
            core.into_vec()
                .into_iter()
                .filter(|diagnostic| diagnostic.severity == acacia_core::DiagnosticSeverity::Error),
            node.id,
            &context,
        ));
    }
    let interface = read_interface(body).map_err(|diagnostics| onto_node(diagnostics, node.id, &context))?;
    stack.push(asset);
    let flat = flatten_with(body, sources, stack);
    stack.pop();
    let flat = flat.map_err(|diagnostics| onto_node(diagnostics, node.id, &context))?;
    Ok(Instance {
        interface,
        body: flat.graph,
        asset,
    })
}

fn used_subgraphs(graph: &GraphDocument) -> Vec<AssetId> {
    graph
        .nodes
        .iter()
        .filter(|node| node.kind.key.as_str() == Keys::NODE_SUBGRAPH)
        .filter_map(used_subgraph)
        .collect()
}

/// The subgraph asset the Subgraph node `node` names.
fn used_subgraph(node: &GraphNode) -> Option<AssetId> {
    match property(node, Keys::PROPERTY_SUBGRAPH) {
        Some(GraphValue::Asset(value)) if value.asset != AssetId::NIL => Some(value.asset),
        _ => None,
    }
}
