use acacia_core::Asset;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

/// A bone of a skeleton, by its position in the skeleton's bone list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BoneIndex {
    pub value: u16,
}

/// Per-bone weight mask controlling blend influence.
/// 0.0 = no influence, 1.0 = full influence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneMask {
    pub(crate) weights: Vec<f32>,
}

impl acacia_core::Resource for BoneMask {}
impl Asset for BoneMask {
    const TYPE_NAME: &'static str = "acacia.animation3d.bonemask";
}

/// `.acaciadata` loader for baked [`BoneMask`] assets, shared by 2D and 3D
/// animation runtime plugins.
pub struct BoneMaskLoader;

impl AssetLoader for BoneMaskLoader {
    type Asset = BoneMask;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<BoneMask, AssetError> {
        acacia_binary::typed_payload::decode(BoneMask::TYPE_NAME, bytes)
            .map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

impl BoneMask {
    /// Creates a bone mask with all weights set to 1.0 (full influence).
    pub fn new(bone_count: u16) -> Self {
        Self {
            weights: vec![1.0; bone_count as usize],
        }
    }

    /// Per-bone weights in bone index order.
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }

    /// Creates a bone mask with all weights set to 0.0 (no influence).
    pub(crate) fn new_empty(bone_count: u16) -> Self {
        Self {
            weights: vec![0.0; bone_count as usize],
        }
    }
}
