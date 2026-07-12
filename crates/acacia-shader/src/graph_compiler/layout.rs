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

use crate::graph_compiler::ir::{GraphIR, MasterType, PortType};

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

/// The sampled-texture dimensionality of a texture property. Drives both the
/// emitted WGSL binding type (`texture_2d`/`texture_cube`/`texture_2d_array`)
/// and the CPU-side bind-group-layout `view_dimension`, which must agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureDim {
    D2,
    Cube,
    D2Array,
}

/// A texture property: a texture + `sampler` binding pair of a given dimension.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureSlot {
    pub name: String,
    pub wgsl_name: String,
    pub texture_binding: u32,
    pub sampler_binding: u32,
    pub dimension: TextureDim,
}

/// The full bind-group-3 layout derived from a graph's exposed properties.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphMaterialLayout {
    pub master: MasterType,
    /// Total uniform buffer size in bytes (0 if there are no uniform fields),
    /// rounded up to a multiple of 16.
    pub uniform_size: u32,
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
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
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
    let mut textures = Vec::new();
    let mut cursor = 0u32;
    let mut next_binding = 1u32; // binding 0 is reserved for the uniform buffer.
    let mut seen = HashSet::new();

    for prop in &graph.properties {
        match prop.port_type {
            Texture2D | TextureCube | Texture2DArray => {
                let dimension = match prop.port_type {
                    TextureCube => TextureDim::Cube,
                    Texture2DArray => TextureDim::D2Array,
                    _ => TextureDim::D2,
                };
                let wgsl_name = unique_name(&sanitize(&prop.name), &mut seen);
                let texture_binding = next_binding;
                let sampler_binding = next_binding + 1;
                next_binding += 2;
                textures.push(TextureSlot {
                    name: prop.name.clone(),
                    wgsl_name,
                    texture_binding,
                    sampler_binding,
                    dimension,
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

    let uniform_size = if uniforms.is_empty() {
        0
    } else {
        round_up(cursor, 16)
    };

    GraphMaterialLayout {
        master: graph.master_type,
        uniform_size,
        uniforms,
        textures,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_compiler::ir::{GraphIR, MasterType, PropertyIR};

    fn graph_with(props: Vec<(&str, PortType)>) -> GraphIR {
        GraphIR {
            name: "t".into(),
            master_type: MasterType::Pbr,
            nodes: vec![],
            edges: vec![],
            properties: props
                .into_iter()
                .map(|(n, ty)| PropertyIR {
                    name: n.to_string(),
                    port_type: ty,
                })
                .collect(),
        }
    }

    #[test]
    fn packs_mixed_types_with_std140_offsets() {
        use PortType::*;
        let layout = compute_layout(&graph_with(vec![
            ("Roughness", Float),
            ("Tiling", Vec2),
            ("Shallow", Color),
        ]));
        // Float at 0, Vec2 aligns to 8, Color (vec4) aligns to 16.
        assert_eq!(layout.uniforms[0].offset, 0);
        assert_eq!(layout.uniforms[1].offset, 8);
        assert_eq!(layout.uniforms[2].offset, 16);
        assert_eq!(layout.uniform_size, 32);
    }

    #[test]
    fn vec3_then_scalar_fills_the_tail() {
        use PortType::*;
        let layout = compute_layout(&graph_with(vec![("N", Vec3), ("S", Float)]));
        assert_eq!(layout.uniforms[0].offset, 0);
        assert_eq!(layout.uniforms[1].offset, 12);
        assert_eq!(layout.uniform_size, 16);
    }

    #[test]
    fn textures_get_binding_pairs() {
        use PortType::*;
        let layout = compute_layout(&graph_with(vec![
            ("Albedo", Texture2D),
            ("Normal", Texture2D),
        ]));
        assert_eq!(layout.textures[0].texture_binding, 1);
        assert_eq!(layout.textures[0].sampler_binding, 2);
        assert_eq!(layout.textures[1].texture_binding, 3);
        assert_eq!(layout.textures[1].sampler_binding, 4);
        assert_eq!(layout.uniform_size, 0);
    }

    #[test]
    fn duplicate_sanitized_names_are_disambiguated() {
        use PortType::*;
        let layout = compute_layout(&graph_with(vec![("a b", Float), ("a_b", Float)]));
        assert_ne!(layout.uniforms[0].wgsl_name, layout.uniforms[1].wgsl_name);
    }
}
