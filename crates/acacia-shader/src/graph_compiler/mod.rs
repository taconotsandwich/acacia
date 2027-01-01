//! Source-independent shader graph compiler core.
//!
//! Lowers a [`GraphIR`] (a DAG of typed nodes) to a naga-validated WGSL
//! surface provider. This module is deliberately *pure*: it depends only on
//! `acacia-shader`'s own preprocessor and `naga`, and emits a WGSL `String`
//! plus plain layout metadata. It does **not** depend on `acacia-material`, so the render-side
//! integration can live there without a dependency cycle
//! (`acacia-material -> acacia-shader`).
//!
//! No parser, persisted asset format, editor, runtime loader, FFI, or generic
//! graph dependency lives here. Those layers can adapt into this private IR
//! without making its numeric node/port representation a source contract.
//!
//! Pipeline: validate -> topological sort -> emit the provider ->
//! `preprocess` it behind the engine sources its surface contract imports ->
//! `naga` parse + validate.

mod dce;
mod emit;
mod helpers;
mod ir;
mod layout;
mod sort;
mod types;
pub(crate) mod validate;

use std::collections::BTreeSet;

use acacia_rhi::TextureViewDimension;

use crate::material_inputs::MaterialInputError;
use crate::preprocessor::preprocess;
use crate::source_provider::InMemorySourceProvider;

use crate::{
    ShaderGraphMaster, ShaderGraphPbrLobes, ShaderGraphReflection, ShaderGraphTexture, ShaderGraphUniform,
    ShaderGraphValue,
};
pub(crate) use ir::{
    CustomFn, EdgeIR, GraphIR, MasterType, NodeIR, NodeId, NodeKind, PortType, PropertyDefault, PropertyIR,
};
use layout::GraphMaterialLayout;

/// Canonical path for the module validation composes. Chosen so that
/// `#import "../common/..."` resolves to `shaders/common/...`, exactly like the
/// hand-written material shaders one directory over (`shaders/unlit/...`).
const GENERATED_ROOT_PATH: &str = "shaders/__graph__/generated.wgsl";

/// The output of compiling a shader graph.
#[derive(Clone, Debug)]
pub(crate) struct CompiledGraph {
    /// The surface provider: the surface functions its master's passes call,
    /// importing nothing and reading the material's properties by name. It
    /// validates with them declared, behind the engine sources its surface
    /// contract imports ([`Self::compose`]).
    pub wgsl: String,
    /// The master/lighting model this graph targets.
    pub master: MasterType,
    /// The extension lobes a PBR master's fed inputs turn on; none for an
    /// unlit master.
    pub lobes: ShaderGraphPbrLobes,
    /// The material's uniform members and texture slots, naming each
    /// property's WGSL identifiers.
    pub layout: GraphMaterialLayout,
    /// Non-fatal diagnostics (e.g. dead nodes eliminated).
    pub warnings: Vec<String>,
}

impl CompiledGraph {
    pub(crate) fn reflection(&self) -> ShaderGraphReflection {
        ShaderGraphReflection {
            master: match self.master {
                MasterType::Unlit => ShaderGraphMaster::Unlit,
                MasterType::Pbr => ShaderGraphMaster::Pbr { lobes: self.lobes },
            },
            uniforms: self
                .layout
                .uniforms
                .iter()
                .map(|field| ShaderGraphUniform {
                    name: field.name.clone(),
                    shader_name: field.wgsl_name.clone(),
                    default: reflected_value(field.ty, field.default.as_ref()),
                })
                .collect(),
            textures: self
                .layout
                .textures
                .iter()
                .map(|slot| {
                    assert_eq!(
                        slot.dimension,
                        TextureViewDimension::D2,
                        "authored shader graphs only expose 2D textures"
                    );
                    ShaderGraphTexture {
                        name: slot.name.clone(),
                        shader_name: format!("{}_texture", slot.wgsl_name),
                        sampler: format!("{}_sampler", slot.wgsl_name),
                        color_space: slot.color_space,
                        wrap_mode: slot.wrap_mode,
                        default_asset: slot.default_asset,
                    }
                })
                .collect(),
        }
    }

    /// The provider behind the engine sources its master's surface contract
    /// imports before it, preprocessed into one module.
    pub(crate) fn compose(&self, defines: &BTreeSet<String>) -> Result<String, CompileError> {
        let mut root = String::from(concat!(
            "#import \"../common/vertex.wgsl\"\n",
            "#import \"../common/color.wgsl\"\n",
            "#import \"../common/screen_uv.wgsl\"\n",
        ));
        if self.master == MasterType::Pbr {
            root.push_str("#import \"../common/material.wgsl\"\n");
            root.push_str("#import \"../pbr/shading/surface.wgsl\"\n");
        }
        root.push_str(&self.layout.inputs()?.declare_after(&self.wgsl));
        preprocess(GENERATED_ROOT_PATH, &root, defines, &common_provider())
            .map(|output| output.wgsl)
            .map_err(|e| CompileError::Preprocess(e.to_string()))
    }
}

/// A uniform's authored default, or the zero of its type.
fn reflected_value(ty: PortType, default: Option<&PropertyDefault>) -> ShaderGraphValue {
    match (ty, default) {
        (PortType::Float, Some(PropertyDefault::Float(value))) => ShaderGraphValue::Float(*value),
        (PortType::Vec2, Some(PropertyDefault::Vec2(value))) => ShaderGraphValue::Vec2(*value),
        (PortType::Vec3, Some(PropertyDefault::Vec3(value))) => ShaderGraphValue::Vec3(*value),
        (PortType::Vec4, Some(PropertyDefault::Vec4(value))) => ShaderGraphValue::Vec4(*value),
        (PortType::Color, Some(PropertyDefault::Color(value))) => ShaderGraphValue::Color(*value),
        (PortType::Int, Some(PropertyDefault::Int(value))) => ShaderGraphValue::Int(*value),
        (PortType::UInt, Some(PropertyDefault::UInt(value))) => ShaderGraphValue::UInt(*value),
        (PortType::Bool, Some(PropertyDefault::Bool(value))) => ShaderGraphValue::Bool(*value),
        (PortType::Float, None) => ShaderGraphValue::Float(0.0),
        (PortType::Vec2, None) => ShaderGraphValue::Vec2([0.0; 2]),
        (PortType::Vec3, None) => ShaderGraphValue::Vec3([0.0; 3]),
        (PortType::Vec4, None) => ShaderGraphValue::Vec4([0.0; 4]),
        (PortType::Color, None) => ShaderGraphValue::Color([0.0; 4]),
        (PortType::Int, None) => ShaderGraphValue::Int(0),
        (PortType::UInt, None) => ShaderGraphValue::UInt(0),
        (PortType::Bool, None) => ShaderGraphValue::Bool(false),
        _ => unreachable!("unsupported reflected uniform type"),
    }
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
    #[error(transparent)]
    MaterialInputs(#[from] MaterialInputError),
    #[error("WGSL preprocessing failed: {0}")]
    Preprocess(String),
    #[error("naga validation failed: {0}")]
    NagaValidation(String),
}

/// Compile a shader graph to fully-resolved, validated WGSL.
///
/// `defines` are variant symbols (e.g. `HAS_NORMAL_MAP`) forwarded to the
/// preprocessor so `#ifdef` blocks resolve identically to hand-written shaders.
pub(crate) fn compile_graph(graph: &GraphIR, defines: &BTreeSet<String>) -> Result<CompiledGraph, CompileError> {
    // Structural validation first, reported as a batch.
    let structural = validate::validate_structure(graph);
    if !structural.is_empty() {
        return Err(CompileError::Validation(
            structural.iter().map(|e| e.to_string()).collect(),
        ));
    }

    let master_id = find_master(graph)?;
    let order = sort::topological_sort(graph)?;

    // Dead node elimination: drop nodes not reachable from the master, warning
    // about each.
    let reachable = dce::reachable_from_master(graph, master_id);
    let mut warnings = Vec::new();
    for node in &graph.nodes {
        if node.id != master_id && !reachable.contains(&node.id) {
            warnings.push(format!("dead node eliminated: {} (id {})", node.kind.label(), node.id));
        }
    }
    let live_order: Vec<NodeId> = order.into_iter().filter(|id| reachable.contains(id)).collect();

    let (wgsl, lobes, layout, emit_warnings) = emit::emit(graph, master_id, &live_order)?;
    warnings.extend(emit_warnings);

    let compiled = CompiledGraph {
        wgsl,
        master: graph.master_type,
        lobes,
        layout,
        warnings,
    };
    validate_wgsl(&compiled.compose(defines)?)?;
    Ok(compiled)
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

/// Provider seeded with the engine sources a surface contract imports before
/// a provider, and what they import.
fn common_provider() -> InMemorySourceProvider {
    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "shaders/common/color.wgsl",
        include_str!("../../../../shaders/common/color.wgsl"),
    );
    provider.insert(
        "shaders/common/uniforms.wgsl",
        include_str!("../../../../shaders/common/uniforms.wgsl"),
    );
    provider.insert(
        "shaders/public/render/camera.wgsl",
        include_str!("../../../../shaders/public/render/camera.wgsl"),
    );
    provider.insert(
        "shaders/common/vertex.wgsl",
        include_str!("../../../../shaders/common/vertex.wgsl"),
    );
    provider.insert(
        "shaders/common/vertex_media.wgsl",
        include_str!("../../../../shaders/common/vertex_media.wgsl"),
    );
    provider.insert(
        "shaders/common/aerial.wgsl",
        include_str!("../../../../shaders/common/aerial.wgsl"),
    );
    provider.insert(
        "shaders/common/froxel.wgsl",
        include_str!("../../../../shaders/common/froxel.wgsl"),
    );
    provider.insert(
        "shaders/common/screen_uv.wgsl",
        include_str!("../../../../shaders/common/screen_uv.wgsl"),
    );
    provider.insert(
        "shaders/common/gbuffer_header.wgsl",
        include_str!("../../../../shaders/common/gbuffer_header.wgsl"),
    );
    provider.insert(
        "shaders/common/material.wgsl",
        include_str!("../../../../shaders/common/material.wgsl"),
    );
    provider.insert(
        "shaders/pbr/shading/surface.wgsl",
        include_str!("../../../../shaders/pbr/shading/surface.wgsl"),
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

/// Parse + validate WGSL with `naga`, identical to the engine's
/// shader variant cache.
fn validate_wgsl(wgsl: &str) -> Result<(), CompileError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| CompileError::NagaValidation(format!("{e:?}")))?;
    let mut validator =
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    validator
        .validate(&module)
        .map(|_| ())
        .map_err(|e| CompileError::NagaValidation(format!("{e:?}")))
}

#[cfg(test)]
#[path = "../tests/graph_compiler/mod.rs"]
mod tests;
