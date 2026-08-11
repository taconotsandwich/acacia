use std::fmt::Write as _;

use acacia_rhi::TextureViewDimension;

use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{GraphIR, NodeIR, NodeId, PortType};
use crate::graph_compiler::layout::GraphMaterialLayout;

use PortType::*;

/// Emit the `MaterialUniforms` struct (with explicit padding) and the
/// `@group(3)` texture/sampler bindings for a property layout.
pub(super) fn emit_bindings(layout: &GraphMaterialLayout) -> String {
    let mut s = String::new();

    if !layout.uniforms.is_empty() {
        s.push_str("struct MaterialUniforms {\n");
        let mut cursor = 0u32;
        let mut pad = 0u32;
        for field in &layout.uniforms {
            while cursor < field.offset {
                let _ = writeln!(s, "    _pad{pad}: f32,");
                pad += 1;
                cursor += 4;
            }
            let _ = writeln!(s, "    {}: {},", field.wgsl_name, wgsl_type(field.ty));
            cursor = field.offset + field.size;
        }
        while cursor < layout.uniform_size {
            let _ = writeln!(s, "    _pad{pad}: f32,");
            pad += 1;
            cursor += 4;
        }
        s.push_str("};\n");
        s.push_str("@group(3) @binding(0) var<uniform> material: MaterialUniforms;\n");
    }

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

/// Validate a swizzle mask: 1-4 chars, all from `xyzw` or all from `rgba`
/// (WGSL forbids mixing the two sets).
pub(super) fn validate_mask(mask: &str) -> Result<(), CompileError> {
    let len = mask.chars().count();
    if len == 0 || len > 4 {
        return Err(CompileError::InvalidSwizzle(mask.to_string()));
    }
    let all_xyzw = mask.chars().all(|c| matches!(c, 'w'..='z'));
    let all_rgba = mask.chars().all(|c| matches!(c, 'r' | 'g' | 'b' | 'a'));
    if !all_xyzw && !all_rgba {
        return Err(CompileError::InvalidSwizzle(mask.to_string()));
    }
    Ok(())
}

/// Format an `f32` as a WGSL float literal, always with a decimal point.
pub(super) fn wgsl_f32(v: f32) -> String {
    if v.is_finite() && v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}
