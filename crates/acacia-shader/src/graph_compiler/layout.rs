//! Material property layout.
//!
//! Exposed `*Property` declarations become either a member of the material
//! uniform struct (`@group(3) @binding(0)`) or a texture+sampler binding pair
//! (`@binding(1..)`). [`GraphMaterialLayout`] names each property's WGSL
//! identifiers; the material shader compiler reads the members' offsets back
//! from the emitted WGSL, so nothing here packs bytes.
//!
//! Members follow the *declared* order, which keeps the layout deterministic
//! and lets the inspector reorder properties meaningfully. The engine-owned
//! surface members follow them.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_rhi::TextureViewDimension;

use crate::graph_compiler::ir::{GraphIR, MasterType, PortType, PropertyDefault};

/// The prefix of the uniform members the engine owns.
const ENGINE_PREFIX: &str = "_acacia_";

/// A scalar/vector property in the material uniform struct.
#[derive(Clone, Debug, PartialEq)]
pub struct UniformField {
    /// Original property name (used by the material inspector / `SetFloat`).
    pub name: String,
    /// Sanitized WGSL identifier for the struct member.
    pub wgsl_name: String,
    pub ty: PortType,
    pub default: Option<PropertyDefault>,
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
    pub wrap_mode: acacia_core::TextureWrapMode,
}

/// The bind-group-3 properties derived from a graph's exposed properties.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphMaterialLayout {
    pub master: MasterType,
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

/// Turn an arbitrary property name into a valid WGSL identifier that does not
/// claim an engine-owned member.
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
    if s.starts_with(ENGINE_PREFIX) {
        s.insert(0, 'p');
    }
    s
}

/// The first of `base`, `base_1`, `base_2`, ... whose identifiers, `suffixes`
/// appended, are all unused; marks them used. Uniform members and texture
/// globals share one set because the material shader names both.
fn unique_name(base: &str, suffixes: &[&str], seen: &mut HashSet<String>) -> String {
    let mut candidate = base.to_string();
    let mut i = 1;
    while suffixes
        .iter()
        .any(|suffix| seen.contains(&format!("{candidate}{suffix}")))
    {
        candidate = format!("{base}_{i}");
        i += 1;
    }
    for suffix in suffixes {
        seen.insert(format!("{candidate}{suffix}"));
    }
    candidate
}

/// Compute the bind-group-3 layout from a graph's declared properties.
pub fn compute_layout(graph: &GraphIR) -> GraphMaterialLayout {
    use PortType::*;

    let mut uniforms = Vec::new();
    let mut textures = Vec::new();
    let mut next_binding = 1u32; // binding 0 is reserved for the uniform buffer.
    let mut seen = HashSet::new();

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
                let wgsl_name = unique_name(&sanitize(&prop.name), &["_texture", "_sampler"], &mut seen);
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
                    wrap_mode: prop.texture_wrap_mode,
                });
            }
            Sampler | SamplerComparison => {
                // Standalone samplers are paired with textures; nothing to do.
            }
            ty => uniforms.push(UniformField {
                name: prop.name.clone(),
                wgsl_name: unique_name(&sanitize(&prop.name), &[""], &mut seen),
                ty,
                default: prop.default_value.clone(),
            }),
        }
    }

    GraphMaterialLayout {
        master: graph.master_type,
        uniforms,
        textures,
    }
}

#[cfg(test)]
#[path = "../tests/graph_compiler/layout/mod.rs"]
mod tests;
