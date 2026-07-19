//! Source-independent shader graph compiler core.
//!
//! Lowers a [`GraphIR`] (a DAG of typed nodes) to naga-validated WGSL. This
//! module is deliberately *pure*: it depends only on `acacia-shader`'s own
//! preprocessor and `naga`, and emits a WGSL `String` (plus, in later
//! milestones, plain layout metadata). It does **not** depend on
//! `acacia-material`, so the render-side integration can live there without a
//! dependency cycle (`acacia-material -> acacia-shader`).
//!
//! No parser, persisted asset format, editor, runtime loader, FFI, or generic
//! graph dependency lives here. Those layers can adapt into this private IR
//! without making its numeric node/port representation a source contract.
//!
//! Pipeline (spec §3.4 / §7): validate -> topological sort -> emit WGSL ->
//! `preprocess` (resolve `#import`) -> `naga` parse + validate.

mod dce;
mod emit;
mod helpers;
mod ir;
mod layout;
mod sort;
mod types;
mod validate;

use std::collections::BTreeSet;

use crate::preprocessor::preprocess;
use crate::source_provider::InMemorySourceProvider;

pub(crate) use ir::{EdgeIR, GraphIR, MasterType, NodeIR, NodeId, NodeKind, PortType, PropertyIR};
use layout::GraphMaterialLayout;

/// Canonical path for the generated root module. Chosen so that
/// `#import "../common/..."` resolves to `shaders/common/...`, exactly like the
/// hand-written material shaders one directory over (`shaders/unlit/...`).
const GENERATED_ROOT_PATH: &str = "shaders/__graph__/generated.wgsl";

/// The output of compiling a shader graph.
#[derive(Clone, Debug)]
pub(crate) struct CompiledGraph {
    /// Fully resolved, naga-validated WGSL (imports already expanded). Ready to
    /// hand to the GPU shader-module store.
    pub wgsl: String,
    /// The master/lighting model this graph targets.
    pub master: MasterType,
    /// Bind-group-3 layout (uniform fields + texture slots) for the render side
    /// to build a matching bind group and resolve property names to offsets.
    pub layout: GraphMaterialLayout,
    /// Non-fatal diagnostics (e.g. dead nodes eliminated). Spec §7.1 stage 4.
    pub warnings: Vec<String>,
}

/// Errors produced while compiling a shader graph. Mirrors the shape of the
/// animation graph's `CompileError`, plus a `NagaValidation` variant for WGSL
/// failures (the engine's shader cache otherwise swallows naga errors behind a
/// magenta fallback, so we surface them here).
#[derive(Debug, thiserror::Error)]
pub(crate) enum CompileError {
    #[error("shader graph has no master node")]
    NoMaster,
    #[error("shader graph has more than one master node")]
    MultipleMasters,
    #[error("cycle detected in shader graph")]
    CycleDetected,
    #[error("edge references unknown node id {0}")]
    UnknownNode(NodeId),
    #[error("duplicate node id {0}")]
    DuplicateNode(NodeId),
    #[error("duplicate edge into node {target} port {port}")]
    DuplicateEdge { target: NodeId, port: u32 },
    #[error("duplicate property name \"{0}\"")]
    DuplicateProperty(String),
    #[error("node {id} ({kind}) is not supported in this build")]
    Unsupported { id: NodeId, kind: &'static str },
    #[error("node {node} is missing a connection on input port {port}")]
    MissingInput { node: NodeId, port: u32 },
    #[error("incompatible types: cannot convert {from:?} to {to:?}")]
    IncompatibleTypes { from: PortType, to: PortType },
    #[error("invalid swizzle mask \"{0}\"")]
    InvalidSwizzle(String),
    #[error("reference to unknown property \"{0}\"")]
    UnknownProperty(String),
    #[error("master input port {port} has an incompatible source type {got:?}")]
    TypeMismatch { port: u32, got: PortType },
    #[error("shader graph validation failed:\n{}", .0.join("\n"))]
    Validation(Vec<String>),
    #[error("WGSL preprocessing failed: {0}")]
    Preprocess(String),
    #[error("naga validation failed: {0}")]
    NagaValidation(String),
}

/// Compile a shader graph to fully-resolved, validated WGSL.
///
/// `defines` are variant symbols (e.g. `HAS_NORMAL_MAP`) forwarded to the
/// preprocessor so `#ifdef` blocks resolve identically to hand-written shaders.
pub(crate) fn compile_graph(
    graph: &GraphIR,
    defines: &BTreeSet<String>,
) -> Result<CompiledGraph, CompileError> {
    // Structural validation first, reported as a batch (spec §7.1 stage 2).
    let structural = validate::validate_structure(graph);
    if !structural.is_empty() {
        return Err(CompileError::Validation(
            structural.iter().map(|e| e.to_string()).collect(),
        ));
    }

    let master_id = find_master(graph)?;
    let order = sort::topological_sort(graph)?;

    // Dead node elimination: drop nodes not reachable from the master, warning
    // about each (spec §7.1 stage 4).
    let reachable = dce::reachable_from_master(graph, master_id);
    let mut warnings = Vec::new();
    for node in &graph.nodes {
        if node.id != master_id && !reachable.contains(&node.id) {
            warnings.push(format!(
                "dead node eliminated: {} (id {})",
                node.kind.label(),
                node.id
            ));
        }
    }
    let live_order: Vec<NodeId> = order
        .into_iter()
        .filter(|id| reachable.contains(id))
        .collect();

    let (raw_wgsl, layout, emit_warnings) = emit::emit(graph, master_id, &live_order)?;
    warnings.extend(emit_warnings);

    let provider = common_provider();
    let output = preprocess(GENERATED_ROOT_PATH, &raw_wgsl, defines, &provider)
        .map_err(|e| CompileError::Preprocess(e.to_string()))?;

    validate_wgsl(&output.wgsl)?;

    Ok(CompiledGraph {
        wgsl: output.wgsl,
        master: graph.master_type,
        layout,
        warnings,
    })
}

/// Locate the single master node, erroring on zero or multiple.
fn find_master(graph: &GraphIR) -> Result<NodeId, CompileError> {
    let mut found = None;
    for node in &graph.nodes {
        if matches!(node.kind, NodeKind::Master) {
            if found.is_some() {
                return Err(CompileError::MultipleMasters);
            }
            found = Some(node.id);
        }
    }
    found.ok_or(CompileError::NoMaster)
}

/// Provider seeded with the canonical common shader files, mirroring
/// `UnlitMaterial::shader_source` in `acacia-material`.
fn common_provider() -> InMemorySourceProvider {
    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "shaders/common/uniforms.wgsl",
        include_str!("../../../../shaders/common/uniforms.wgsl"),
    );
    provider.insert(
        "shaders/common/vertex.wgsl",
        include_str!("../../../../shaders/common/vertex.wgsl"),
    );
    // vertex.wgsl `#import`s instance.wgsl for the GPU-driven instancing model
    // matrix (added with advanced-rendering), so the graph preprocessor must be
    // able to resolve it too.
    provider.insert(
        "shaders/common/instance.wgsl",
        include_str!("../../../../shaders/common/instance.wgsl"),
    );
    provider
}

/// Parse + validate WGSL with `naga` (version 28), identical to the engine's
/// shader variant cache.
fn validate_wgsl(wgsl: &str) -> Result<(), CompileError> {
    let module = naga::front::wgsl::parse_str(wgsl)
        .map_err(|e| CompileError::NagaValidation(format!("{e:?}")))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .map(|_| ())
        .map_err(|e| CompileError::NagaValidation(format!("{e:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: NodeId, kind: NodeKind) -> NodeIR {
        NodeIR { id, kind }
    }

    fn edge(source_node: NodeId, target_node: NodeId, target_port: u32) -> EdgeIR {
        EdgeIR {
            source_node,
            source_port: 0,
            target_node,
            target_port,
        }
    }

    fn graph(master_type: MasterType, nodes: Vec<NodeIR>, edges: Vec<EdgeIR>) -> GraphIR {
        GraphIR {
            name: "CompilerSeam".into(),
            master_type,
            nodes,
            edges,
            properties: vec![],
        }
    }

    #[test]
    fn emits_naga_valid_unlit_and_pbr_outputs() {
        let unlit = graph(
            MasterType::Unlit,
            vec![
                node(1, NodeKind::ConstVec4([0.2, 0.4, 0.6, 1.0])),
                node(100, NodeKind::Master),
            ],
            vec![edge(1, 100, 0)],
        );
        let unlit = compile_graph(&unlit, &BTreeSet::new()).expect("unlit graph");
        assert_eq!(unlit.master, MasterType::Unlit);
        assert!(unlit
            .wgsl
            .contains("fn fs_main(in: VertexOutput) -> @location(0) vec4<f32>"));

        let pbr = graph(
            MasterType::Pbr,
            vec![
                node(1, NodeKind::ConstVec3([0.2, 0.4, 0.6])),
                node(2, NodeKind::ConstFloat(0.75)),
                node(100, NodeKind::Master),
            ],
            vec![edge(1, 100, 0), edge(2, 100, 3)],
        );
        let pbr = compile_graph(&pbr, &BTreeSet::new()).expect("PBR graph");
        assert_eq!(pbr.master, MasterType::Pbr);
        assert!(pbr.wgsl.contains("struct GBufferOutput"));
        assert!(pbr
            .wgsl
            .contains("fn fs_main(in: VertexOutput) -> GBufferOutput"));
        assert!(pbr.wgsl.contains("out.metallic_roughness"));
    }

    #[test]
    fn lowering_is_stable_across_ir_declaration_order() {
        let nodes = vec![
            node(1, NodeKind::ConstFloat(0.25)),
            node(2, NodeKind::ConstFloat(0.5)),
            node(3, NodeKind::Add),
            node(100, NodeKind::Master),
        ];
        let edges = vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 100, 0)];
        let ordered = graph(MasterType::Unlit, nodes.clone(), edges.clone());
        let shuffled = graph(
            MasterType::Unlit,
            nodes.into_iter().rev().collect(),
            edges.into_iter().rev().collect(),
        );

        let a = compile_graph(&ordered, &BTreeSet::new()).expect("ordered graph");
        let b = compile_graph(&shuffled, &BTreeSet::new()).expect("shuffled graph");

        assert_eq!(a.wgsl, b.wgsl);
        assert_eq!(a.layout, b.layout);
        assert_eq!(a.warnings, b.warnings);
    }
}
