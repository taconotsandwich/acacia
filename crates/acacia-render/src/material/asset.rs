//! The asset type a typed material reference names.

use acacia_core::{Asset, Resource};

/// A material asset, as `AssetRef<Material>` names one. It has no value: the
/// engine keeps what a material holds in stores of its own, whether the
/// material is a built-in one or one over a project shader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {}

impl Resource for Material {}

impl Asset for Material {
    const TYPE_NAME: &'static str = "Material";
}
