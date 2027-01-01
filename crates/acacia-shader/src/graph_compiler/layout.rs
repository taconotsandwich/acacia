//! Material property layout.
//!
//! Exposed `*Property` declarations become either a member of the material
//! uniform struct or a texture and the sampler it is read with.
//! [`GraphMaterialLayout`] names each property's WGSL identifiers in the
//! *declared* order, which the inspector shows them in; [`MaterialInputs`]
//! declares and numbers them, as it does for a hand-written shader.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_rhi::TextureViewDimension;

use crate::graph_compiler::ir::{GraphIR, MasterType, PortType, PropertyDefault};
use crate::material_inputs::{MaterialInputError, MaterialInputType, MaterialInputs, is_engine_owned};
use crate::reserved_names::reserved_by;

/// The bind group of a 3D material.
const MATERIAL_GROUP: u32 = 3;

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

/// A texture property: a texture of a given dimension and its sampler.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureSlot {
    pub name: String,
    pub wgsl_name: String,
    pub dimension: TextureViewDimension,
    pub default_asset: Option<AssetId>,
    pub color_space: acacia_core::TextureColorSpace,
    pub wrap_mode: acacia_core::TextureWrapMode,
}

/// The material properties derived from a graph's exposed properties.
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

    /// The inputs the surface's shader reads, which its source does not
    /// declare.
    pub fn inputs(&self) -> Result<MaterialInputs, MaterialInputError> {
        let textures: Vec<_> = self
            .textures
            .iter()
            .map(|slot| {
                let ty = match slot.dimension {
                    TextureViewDimension::D2 => MaterialInputType::Texture2D,
                    TextureViewDimension::Cube => MaterialInputType::TextureCube,
                    TextureViewDimension::D2Array => MaterialInputType::Texture2DArray,
                    other => unreachable!("unsupported graph material texture dimension: {other:?}"),
                };
                (format!("{}_texture", slot.wgsl_name), ty)
            })
            .collect();
        let samplers: Vec<_> = self
            .textures
            .iter()
            .map(|slot| format!("{}_sampler", slot.wgsl_name))
            .collect();
        let uniforms = self
            .uniforms
            .iter()
            .map(|field| (field.wgsl_name.as_str(), uniform_type(field.ty)));
        MaterialInputs::new(
            MATERIAL_GROUP,
            true,
            uniforms.chain(textures.iter().map(|(name, ty)| (name.as_str(), *ty))),
            samplers.iter().map(String::as_str),
        )
    }
}

fn uniform_type(ty: PortType) -> MaterialInputType {
    match ty {
        PortType::Float => MaterialInputType::Float,
        PortType::Vec2 => MaterialInputType::Vec2,
        PortType::Vec3 => MaterialInputType::Vec3,
        PortType::Vec4 | PortType::Color => MaterialInputType::Vec4,
        PortType::Int => MaterialInputType::Int,
        PortType::UInt | PortType::Bool => MaterialInputType::UInt,
        other => unreachable!("a {other:?} graph property has no uniform member"),
    }
}

/// Turn an arbitrary property name into a shader identifier that does not
/// claim an engine-owned name or a prefix GLSL reserves. Runs of other characters become one
/// underscore, since GLSL reserves two in a row.
fn sanitize(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('_') {
            s.push('_');
        }
    }
    s.truncate(s.trim_end_matches('_').len());
    if s.is_empty() {
        s.push_str("property");
    }
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    // No suffix frees a name that its prefix reserves.
    if is_engine_owned(&s) || s.starts_with("gl_") {
        s.insert(0, 'p');
    }
    s
}

/// The first of `base`, `base_1`, `base_2`, ... whose identifiers, `suffixes`
/// appended, are all unused and not reserved by a shading language; marks
/// them used. Uniform members and texture globals share one set because the
/// material shader names both.
fn unique_name(base: &str, suffixes: &[&str], seen: &mut HashSet<String>) -> String {
    let mut candidate = base.to_string();
    let mut i = 1;
    while suffixes.iter().any(|suffix| {
        let name = format!("{candidate}{suffix}");
        seen.contains(&name) || reserved_by(&name).is_some()
    }) {
        candidate = format!("{base}_{i}");
        i += 1;
    }
    for suffix in suffixes {
        seen.insert(format!("{candidate}{suffix}"));
    }
    candidate
}

/// Compute the material layout from a graph's declared properties.
pub fn compute_layout(graph: &GraphIR) -> GraphMaterialLayout {
    use PortType::*;

    let mut uniforms = Vec::new();
    let mut textures = Vec::new();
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
                let default_asset = match &prop.default_value {
                    Some(PropertyDefault::Texture2D(asset)) => Some(*asset),
                    None => None,
                    Some(_) => unreachable!("property default type was validated"),
                };
                textures.push(TextureSlot {
                    name: prop.name.clone(),
                    wgsl_name,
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
