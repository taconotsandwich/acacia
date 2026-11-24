use std::fmt::Write as _;

use acacia_rhi::TextureViewDimension;

use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{GraphIR, NodeIR, NodeId, PortType};
use crate::graph_compiler::layout::GraphMaterialLayout;

use PortType::*;

/// Emit the `MaterialUniforms` struct, the authored members in declared order
/// and then the engine-owned surface members, and the `@group(3)`
/// texture/sampler bindings for a property layout.
pub(super) fn emit_bindings(layout: &GraphMaterialLayout) -> String {
    let mut s = String::new();

    s.push_str("struct MaterialUniforms {\n");
    for field in &layout.uniforms {
        let _ = writeln!(s, "    {}: {},", field.wgsl_name, wgsl_type(field.ty));
    }
    s.push_str("    _acacia_alpha_cutoff: f32,\n");
    s.push_str("    _acacia_double_sided: u32,\n");
    s.push_str("};\n");
    s.push_str("@group(3) @binding(0) var<uniform> material: MaterialUniforms;\n");

    for tex in &layout.textures {
        let wgsl_ty = match tex.dimension {
            TextureViewDimension::D2 => "texture_2d<f32>",
            TextureViewDimension::Cube => "texture_cube<f32>",
            TextureViewDimension::D2Array => "texture_2d_array<f32>",
            other => unreachable!("unsupported graph material texture dimension: {other:?}"),
        };
        let _ = writeln!(
            s,
            "@group(3) @binding({}) var {}_texture: {wgsl_ty};",
            tex.texture_binding, tex.wgsl_name
        );
        let _ = writeln!(
            s,
            "@group(3) @binding({}) var {}_sampler: sampler;",
            tex.sampler_binding, tex.wgsl_name
        );
    }

    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// WGSL type name for a uniform field type.
fn wgsl_type(ty: PortType) -> &'static str {
    match ty {
        Float => "f32",
        Vec2 => "vec2<f32>",
        Vec3 => "vec3<f32>",
        Vec4 | Color => "vec4<f32>",
        Int => "i32",
        UInt => "u32",
        Bool => "u32",
        Mat3 => "mat3x3<f32>",
        Mat4 => "mat4x4<f32>",
        _ => "f32",
    }
}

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
