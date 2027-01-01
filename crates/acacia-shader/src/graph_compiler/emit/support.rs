use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{GraphIR, NodeIR, NodeId};

pub(super) fn vec4_literal(v: &[f32; 4]) -> String {
    format!(
        "vec4<f32>({}, {}, {}, {})",
        wgsl_f32(v[0]),
        wgsl_f32(v[1]),
        wgsl_f32(v[2]),
        wgsl_f32(v[3])
    )
}

pub(super) fn node_by_id(graph: &GraphIR, id: NodeId) -> Result<&NodeIR, CompileError> {
    graph
        .nodes
        .iter()
        .find(|n| n.id == id)
        .ok_or(CompileError::UnknownNode(id))
}

/// Format an `f32` as a WGSL float literal, always with a decimal point.
pub(super) fn wgsl_f32(v: f32) -> String {
    if v.is_finite() && v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}
