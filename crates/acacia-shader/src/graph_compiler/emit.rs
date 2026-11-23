//! WGSL emission.
//!
//! Each value node is lowered to one (or, for `Split`, several) `let` bindings
//! in the fragment body; the master node consumes the resulting values. Inputs
//! are resolved through the graph's edges and implicitly coerced via the type
//! lattice ([`crate::graph_compiler::types`]).
//!
//! The emitter produces *pre-preprocessor* WGSL (with `#import "../common/..."`)
//! so generated shaders are identical-in-kind to hand-written ones; the caller
//! resolves imports through `preprocess()`.

mod masters;
mod nodes;
mod operations;
mod support;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::graph_compiler::CompileError;
use crate::graph_compiler::helpers::builtin_helper;
use crate::graph_compiler::ir::{GraphIR, MasterType, NodeId, PortType};
use crate::graph_compiler::layout::{GraphMaterialLayout, compute_layout};
use crate::graph_compiler::types::coerce_expr;

use support::{emit_bindings, node_by_id, vec4_literal, wgsl_f32};

/// Emit pre-preprocessor WGSL, the property layout, and any non-fatal warnings.
pub fn emit(
    graph: &GraphIR,
    master_id: NodeId,
    order: &[NodeId],
) -> Result<(String, GraphMaterialLayout, Vec<String>), CompileError> {
    let mut ctx = EmitCtx::new(graph, compute_layout(graph));

    for &id in order {
        if id == master_id {
            continue;
        }
        let node = node_by_id(graph, id)?;
        ctx.emit_node(node)?;
    }

    let fragment = match graph.master_type {
        MasterType::Unlit => ctx.emit_unlit_master(master_id)?,
        MasterType::Pbr => ctx.emit_pbr_master(master_id)?,
    };

    let mut out = String::new();
    let _ = writeln!(out, "// {}", graph.name);
    out.push_str("#import \"../common/uniforms.wgsl\"\n");
    out.push_str("#import \"../common/vertex.wgsl\"\n");
    if ctx.helpers.contains("sg_linear_to_srgb") || ctx.helpers.contains("sg_srgb_to_linear") {
        out.push_str("#import \"../common/color.wgsl\"\n");
    }
    out.push('\n');
    if ctx.helpers.contains("ndc_to_uv") {
        out.push_str("#import \"../common/screen_uv.wgsl\"\n");
    }
    out.push_str(&emit_bindings(&ctx.layout));
    // Shared helper functions, emitted once, in deterministic order, before the
    // fragment so they are declared before use.
    for id in &ctx.helpers {
        if let Some(body) = builtin_helper(id) {
            out.push_str(body);
            out.push('\n');
        }
    }
    for body in ctx.custom_fns.values() {
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    if graph.master_type == MasterType::Pbr {
        out.push_str("#import \"../common/gbuffer_output.wgsl\"\n");
        out.push_str("#import \"../pbr/gbuffer_encode.wgsl\"\n\n");
    }
    out.push_str(&fragment);

    let EmitCtx { layout, warnings, .. } = ctx;
    Ok((out, layout, warnings))
}

/// A WGSL value reference (`let` name) plus its graph type.
#[derive(Clone)]
struct EmittedExpr {
    name: String,
    ty: PortType,
}

struct EmitCtx<'g> {
    graph: &'g GraphIR,
    layout: GraphMaterialLayout,
    /// `(source_node, source_port) -> emitted value`.
    values: HashMap<(NodeId, u32), EmittedExpr>,
    /// Accumulated `let` statements for the fragment body.
    body: String,
    /// Built-in helper function ids referenced by the graph (emitted once).
    helpers: BTreeSet<&'static str>,
    /// Custom-function bodies, keyed by name (deduped, emitted once).
    custom_fns: BTreeMap<String, String>,
    warnings: Vec<String>,
}

impl<'g> EmitCtx<'g> {
    fn new(graph: &'g GraphIR, layout: GraphMaterialLayout) -> Self {
        Self {
            graph,
            layout,
            values: HashMap::new(),
            body: String::new(),
            helpers: BTreeSet::new(),
            custom_fns: BTreeMap::new(),
            warnings: Vec::new(),
        }
    }

    /// Require an input and coerce it to `to` in one step.
    fn req_coerced(&mut self, node: NodeId, port: u32, to: PortType) -> Result<String, CompileError> {
        let (name, from) = self.req(node, port)?;
        self.coerce(&name, from, to)
    }

    /// The value feeding `(node, port)`, if any edge connects there.
    fn input(&self, node: NodeId, port: u32) -> Option<(String, PortType)> {
        let edge = self
            .graph
            .edges
            .iter()
            .find(|e| e.target_node == node && e.target_port == port)?;
        self.values
            .get(&(edge.source_node, edge.source_port))
            .map(|v| (v.name.clone(), v.ty))
    }

    /// Required input — errors if nothing is connected.
    fn req(&self, node: NodeId, port: u32) -> Result<(String, PortType), CompileError> {
        self.input(node, port).ok_or(CompileError::MissingInput { node, port })
    }

    /// Coerce `expr` (of type `from`) to `to`, recording a warning if lossy.
    fn coerce(&mut self, expr: &str, from: PortType, to: PortType) -> Result<String, CompileError> {
        match coerce_expr(expr, from, to) {
            Some((s, lossy)) => {
                if lossy {
                    self.warnings
                        .push(format!("lossy implicit conversion {from:?} -> {to:?}"));
                }
                Ok(s)
            }
            None => Err(CompileError::IncompatibleTypes { from, to }),
        }
    }

    /// Coerce an optional input, falling back to `default` when unconnected.
    fn opt_coerced(&mut self, node: NodeId, port: u32, to: PortType, default: &str) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((name, from)) => self.coerce(&name, from, to),
            None => Ok(default.to_string()),
        }
    }

    fn push_let(&mut self, name: &str, expr: &str) {
        let _ = writeln!(self.body, "    let {name} = {expr};");
    }
}
