//! Per-object material overrides: values a renderer entity draws in place of
//! its material's own, keyed by property, never saved.
//!
//! Every `MeshRenderer`, `BillboardRenderer` and `Decal` carries a
//! [`MaterialOverrides`]. A write is checked against the binding layout of
//! the renderer's material when that layout is known, and held until the
//! material loads when it is not; `bind_material_overrides` judges the held
//! writes and drops the values set for a material of another layout.

use acacia_core::MaterialPipelineKind;
use acacia_ecs::Component;
use acacia_render::material::{MaterialPropertyKind, material_property_key};

use crate::engine;

#[path = "../../../bindings/output/material_property_keys.rs"]
pub(crate) mod material_property_keys;
#[cfg(feature = "native-scripts")]
mod script_world;

/// The per-object material overrides of a renderer entity: values drawn in
/// place of its material's own, never saved.
#[derive(Clone, Debug, Default, Component)]
pub struct MaterialOverrides {
    pub(crate) state: engine::MaterialOverridesState,
}

/// A material property named by the xxh64 hash of its name, the key project
/// material shaders and the built-in kinds share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialPropertyKey(u64);

impl MaterialPropertyKey {
    /// The key of the property `name`.
    pub fn new(name: &str) -> Self {
        Self(material_property_key(name))
    }

    pub(crate) const fn bits(self) -> u64 {
        self.0
    }

    pub(crate) const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }
}

/// Why a material override call failed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MaterialOverrideError {
    /// The node is dead or has no `MeshRenderer`, `BillboardRenderer` or `Decal`.
    #[error("the node is dead or has no MeshRenderer, BillboardRenderer or Decal")]
    MissingRenderer,
    /// The node has more than one renderer that names a material.
    #[error("the node has more than one renderer that names a material")]
    SeveralRenderers,
    /// The app has no material layouts, or does not expose them to scripts.
    #[error("the app has no material binding layouts")]
    MissingMaterialLayouts,
    /// The renderer's material has no property with this key.
    #[error("the renderer's material has no property with key {key:?}")]
    UnknownProperty { key: MaterialPropertyKey },
    /// The property's kind is not the kind this call sets or reads.
    #[error("the material property with key {key:?} is not of the kind this call sets or reads")]
    PropertyKindMismatch { key: MaterialPropertyKey },
    /// Two of the material's property names hash to this key.
    #[error("two of the material's property names hash to key {key:?}")]
    PropertyKeyCollision { key: MaterialPropertyKey },
    /// A float, vector or color component is NaN or infinite.
    #[error("a component of the value for key {key:?} is NaN or infinite")]
    NotFinite { key: MaterialPropertyKey },
    /// A texture override was nil; `clear` restores the material's texture.
    #[error("the texture for key {key:?} is nil; clear the key to draw the material's own texture")]
    NilTexture { key: MaterialPropertyKey },
    /// The set already holds `MAX_MATERIAL_OVERRIDES` entries.
    #[error("the renderer already holds the most material overrides a set takes")]
    TooManyOverrides,
}

/// Each built-in kind with the domain its binding signature hashes first and
/// the kind and name of every overridable property, in layout order.
type BuiltinMaterialLayouts = &'static [(
    MaterialPipelineKind,
    &'static [u8],
    &'static [(&'static str, MaterialPropertyKind)],
)];

#[cfg(test)]
#[path = "tests/material_overrides/mod.rs"]
mod tests;
