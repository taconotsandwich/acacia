use acacia_ecs::Component;
use acacia_loader::{AssetError, AssetLoader, Handle, LoadContext};
use serde::{Deserialize, Serialize};

use crate::curve::AnimationCurve;

const SCOPED_MORPH_PREFIX: &str = "__acacia_node_morph/";

pub fn scoped_morph_target_name(bone_index: u16, target_name: &str) -> String {
    format!("{SCOPED_MORPH_PREFIX}{bone_index}/{target_name}")
}

pub fn parse_scoped_morph_target_name(name: &str) -> Option<(u16, &str)> {
    let scoped = name.strip_prefix(SCOPED_MORPH_PREFIX)?;
    let (bone, target) = scoped.split_once('/')?;
    Some((bone.parse().ok()?, target))
}

/// A single morph target describing vertex displacements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorphTarget {
    pub name: String,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Collection of morph targets with a shared delta buffer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorphTargetData {
    pub vertex_count: u32,
    pub targets: Vec<MorphTarget>,
}

impl acacia_core::Resource for MorphTargetData {}
impl acacia_core::Asset for MorphTargetData {
    const TYPE_NAME: &'static str = "acacia.animation3d.morphtargetdata";
}

pub struct MorphTargetLoader;

impl AssetLoader for MorphTargetLoader {
    type Asset = MorphTargetData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<MorphTargetData, AssetError> {
        crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// References a shared morph target asset for the mesh on this entity.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.MorphTargetRef",
    category = Animation,
    dimension = Requires3D
)]
pub struct MorphTargetRef {
    #[node_component(rename = "Morphs")]
    pub morphs: Handle<MorphTargetData>,
}

/// An animation track that drives a single morph target's weight over time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorphTrack {
    pub target_name: String,
    pub weights: AnimationCurve<f32>,
}

/// ECS component holding active morph target weights for an entity.
/// Stores only non-zero weights as `(target_name, weight)` pairs.
#[derive(Debug, Clone, Component, Serialize, Deserialize, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.MorphWeights",
    category = Animation,
    classification = hidden_serializable,
    dimension = Requires3D
)]
pub struct MorphWeights {
    #[node_component(
        rename = "Weights",
        group = crate::node_descriptors::MorphWeightsTable
    )]
    pub weights: Vec<(String, f32)>,
}

impl MorphWeights {
    /// Create an empty morph weights component.
    pub fn new() -> Self {
        Self {
            weights: Vec::new(),
        }
    }

    /// Set the weight for the named morph target.
    /// If `weight` is `0.0`, the entry is removed.
    pub fn set_weight(&mut self, name: &str, weight: f32) {
        if weight == 0.0 {
            self.weights.retain(|(n, _)| n != name);
        } else if let Some(entry) = self.weights.iter_mut().find(|(n, _)| n == name) {
            entry.1 = weight;
        } else {
            self.weights.push((name.to_owned(), weight));
        }
    }

    /// Get the weight for the named morph target, returning `0.0` if not found.
    pub fn get_weight(&self, name: &str) -> f32 {
        self.weights
            .iter()
            .find(|(n, _)| n == name)
            .map_or(0.0, |(_, w)| *w)
    }

    pub fn is_empty(&self) -> bool {
        self.weights.is_empty()
    }
}

impl Default for MorphWeights {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_morph_weights_set_get() {
        let mut mw = MorphWeights::new();
        mw.set_weight("smile", 0.75);
        assert!((mw.get_weight("smile") - 0.75).abs() < 1e-5);
        assert!((mw.get_weight("blink") - 0.0).abs() < 1e-5);

        // Update existing weight.
        mw.set_weight("smile", 0.5);
        assert!((mw.get_weight("smile") - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_morph_weights_remove_zero() {
        let mut mw = MorphWeights::new();
        mw.set_weight("frown", 1.0);
        assert_eq!(mw.weights.len(), 1);

        mw.set_weight("frown", 0.0);
        assert_eq!(mw.weights.len(), 0);
        assert!((mw.get_weight("frown") - 0.0).abs() < 1e-5);
    }
}
