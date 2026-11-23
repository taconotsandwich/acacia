//! Material property layout.
//!
//! Exposed `*Property` declarations become either a field in the per-material
//! uniform buffer (`@group(3) @binding(0)`) or a texture+sampler binding pair
//! (`@binding(1..)`). [`GraphMaterialLayout`] is the metadata the render-side
//! integration (`acacia-material`) consumes to build a matching bind-group
//! layout and to resolve `SetFloat("name", v)` to a byte offset.
//!
//! Uniform fields are packed in *declared order* with explicit padding, per the
//! WGSL uniform address-space rules (16-byte alignment for vec3/vec4/color,
//! 8 for vec2, 4 for scalars; struct size rounded up to 16). Declared order
//! (not alignment-sorted) keeps the layout deterministic and lets the inspector
//! reorder properties meaningfully.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_rhi::TextureViewDimension;

use crate::graph_compiler::ir::{GraphIR, MasterType, PortType, PropertyDefault};

/// A scalar/vector property packed into the material uniform buffer.
#[derive(Clone, Debug, PartialEq)]
pub struct UniformField {
    /// Original property name (used by the material inspector / `SetFloat`).
    pub name: String,
    /// Sanitized WGSL identifier for the struct field.
    pub wgsl_name: String,
    pub ty: PortType,
    /// Byte offset within the uniform buffer.
    pub offset: u32,
    /// Byte size of the value (vec3 occupies 12 even though it aligns to 16).
    pub size: u32,
}

/// A texture property: a texture + `sampler` binding pair of a given dimension.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureSlot {
    pub name: String,
    pub wgsl_name: String,
    pub texture_binding: u32,
    pub sampler_binding: u32,
    pub dimension: TextureViewDimension,
    pub default_asset: Option<AssetId>,
    pub color_space: acacia_core::TextureColorSpace,
}

/// The full bind-group-3 layout derived from a graph's exposed properties.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphMaterialLayout {
    pub master: MasterType,
    /// Total uniform buffer size in bytes, rounded up to a multiple of 16.
    pub uniform_size: u32,
    pub alpha_cutoff_offset: u32,
    /// Packed little-endian defaults, including layout padding.
    pub uniform_defaults: Vec<u8>,
    pub uniforms: Vec<UniformField>,
    pub textures: Vec<TextureSlot>,
}

impl GraphMaterialLayout {
    pub fn uniform_field(&self, name: &str) -> Option<&UniformField> {
        self.uniforms.iter().find(|u| u.name == name)
    }

    pub fn texture(&self, name: &str) -> Option<&TextureSlot> {
        self.textures.iter().find(|t| t.name == name)
    }
}

/// WGSL uniform address-space alignment and size for a scalar/vector type.
fn align_size(ty: PortType) -> (u32, u32) {
    use PortType::*;
    match ty {
        Float | Int | UInt | Bool => (4, 4),
        Vec2 => (8, 8),
        Vec3 => (16, 12),
        Vec4 | Color => (16, 16),
        Mat3 => (16, 48),
        Mat4 => (16, 64),
        // textures/samplers are not uniform fields.
        _ => (4, 4),
    }
}

fn round_up(value: u32, align: u32) -> u32 {
    value.div_ceil(align) * align
}

/// Turn an arbitrary property name into a valid WGSL identifier.
fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() {
        s.push('_');
    }
    if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

/// Ensure the sanitized name is unique among already-used WGSL identifiers.
fn unique_name(base: &str, seen: &mut HashSet<String>) -> String {
    let mut candidate = base.to_string();
    let mut i = 1;
    while seen.contains(&candidate) {
        candidate = format!("{base}_{i}");
        i += 1;
    }
    seen.insert(candidate.clone());
    candidate
}

/// Compute the bind-group-3 layout from a graph's declared properties.
pub fn compute_layout(graph: &GraphIR) -> GraphMaterialLayout {
    use PortType::*;

    let mut uniforms = Vec::new();
    let mut authored_uniform_defaults = Vec::new();
    let mut textures = Vec::new();
    let mut cursor = 0u32;
    let mut next_binding = 1u32; // binding 0 is reserved for the uniform buffer.
    let mut seen = HashSet::from(["alpha_cutoff".to_owned()]);

    for prop in &graph.properties {
        if let Some(default) = &prop.default_value {
            debug_assert_eq!(default.port_type(), prop.port_type);
        }
        match prop.port_type {
            Texture2D | TextureCube | Texture2DArray => {
                let dimension = match prop.port_type {
                    TextureCube => TextureViewDimension::Cube,
                    Texture2DArray => TextureViewDimension::D2Array,
                    _ => TextureViewDimension::D2,
                };
                let wgsl_name = unique_name(&sanitize(&prop.name), &mut seen);
                let texture_binding = next_binding;
                let sampler_binding = next_binding + 1;
                next_binding += 2;
                let default_asset = match &prop.default_value {
                    Some(PropertyDefault::Texture2D(asset)) => Some(*asset),
                    None => None,
                    Some(_) => unreachable!("property default type was validated"),
                };
                textures.push(TextureSlot {
                    name: prop.name.clone(),
                    wgsl_name,
                    texture_binding,
                    sampler_binding,
                    dimension,
                    default_asset,
                    color_space: prop.texture_color_space,
                });
            }
            Sampler | SamplerComparison => {
                // Standalone samplers are paired with textures; nothing to do.
            }
            ty => {
                let (align, size) = align_size(ty);
                let offset = round_up(cursor, align);
                cursor = offset + size;
                let wgsl_name = unique_name(&sanitize(&prop.name), &mut seen);
                if let Some(default) = &prop.default_value {
                    authored_uniform_defaults.push((offset, default.clone()));
                }
                uniforms.push(UniformField {
                    name: prop.name.clone(),
                    wgsl_name,
                    ty,
                    offset,
                    size,
                });
            }
        }
    }

    let alpha_cutoff_offset = cursor;
    let uniform_size = round_up(cursor + 4, 16);
    let mut uniform_defaults = vec![0; uniform_size as usize];
    for (offset, default) in authored_uniform_defaults {
        let bytes = uniform_default_bytes(&default);
        let offset = offset as usize;
        uniform_defaults[offset..offset + bytes.len()].copy_from_slice(&bytes);
    }

    GraphMaterialLayout {
        master: graph.master_type,
        uniform_size,
        alpha_cutoff_offset,
        uniform_defaults,
        uniforms,
        textures,
    }
}

fn uniform_default_bytes(default: &PropertyDefault) -> Vec<u8> {
    let mut bytes = Vec::new();
    match default {
        PropertyDefault::Float(value) => bytes.extend_from_slice(&value.to_le_bytes()),
        PropertyDefault::Vec2(values) => push_f32s(&mut bytes, values),
        PropertyDefault::Vec3(values) => push_f32s(&mut bytes, values),
        PropertyDefault::Vec4(values) | PropertyDefault::Color(values) => push_f32s(&mut bytes, values),
        PropertyDefault::Texture2D(_) => unreachable!("textures are not uniform defaults"),
    }
    bytes
}

fn push_f32s<const N: usize>(bytes: &mut Vec<u8>, values: &[f32; N]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

#[cfg(test)]
#[path = "../tests/graph_compiler/layout/mod.rs"]
mod tests;
