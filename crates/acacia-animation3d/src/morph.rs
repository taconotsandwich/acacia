use acacia_curve::Curve;
use acacia_ecs::Component;
use acacia_loader::{AssetError, AssetLoader, Handle, LoadContext};
use serde::{Deserialize, Serialize};

const SCOPED_MORPH_PREFIX: &str = "__acacia_node_morph/";
const MORPH_BINDING_DOMAIN: &[u8] = b"Acacia.MorphBinding\0";

/// Hash the morph target names a generated binding was written against.
///
/// Names are hashed sorted, so the signature describes the set of targets a
/// mesh exposes rather than the order its importer happened to emit them in.
/// Callers pass the signature back with every weight write; a mismatch means
/// the mesh changed under a binding that was generated from the old names.
pub fn morph_binding_signature<S: AsRef<str>>(names: &[S]) -> u64 {
    let mut sorted: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    sorted.sort_unstable();
    let mut schema = Vec::from(MORPH_BINDING_DOMAIN);
    for name in sorted {
        schema.extend_from_slice(name.as_bytes());
        schema.push(0);
    }
    xxhash_rust::xxh64::xxh64(&schema, 0)
}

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
    /// Weight authored on the source target before animation is applied.
    pub default_weight: f32,
    pub position_deltas: Vec<[f32; 3]>,
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Collection of morph targets with a shared delta buffer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorphTargetData {
    pub(crate) vertex_count: u32,
    pub(crate) targets: Vec<MorphTarget>,
}

impl MorphTargetData {
    /// The binding signature for this asset's target names.
    pub(crate) fn binding_signature(&self) -> u64 {
        let names: Vec<&str> = self.targets.iter().map(|target| target.name.as_str()).collect();
        morph_binding_signature(&names)
    }
}

/// The renderer uploads each loaded asset's deltas once and shares them.
#[cfg(feature = "runtime-render")]
impl acacia_render3d::MorphTargetSource for MorphTargetData {
    fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    fn target_count(&self) -> usize {
        self.targets.len()
    }

    fn target(&self, index: usize) -> acacia_render3d::MorphTargetDeltas<'_> {
        let target = &self.targets[index];
        acacia_render3d::MorphTargetDeltas {
            positions: &target.position_deltas,
            normals: &target.normal_deltas,
        }
    }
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
    icon = acacia_node::EditorIcons::ADJUSTMENTS_HORIZONTAL,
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
    #[serde(with = "crate::clip::acl_curve::serde_curve")]
    pub weights: Curve<f32>,
}

/// ECS component holding active morph target weights for an entity.
/// Manual values are sparse; animation may retain an explicit zero so a track
/// can override a non-zero [`MorphTarget::default_weight`].
#[derive(Debug, Clone, Component, Serialize, Deserialize, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.MorphWeights",
    icon = acacia_node::EditorIcons::ADJUSTMENTS_HORIZONTAL,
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
        Self { weights: Vec::new() }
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
        self.weights.iter().find(|(n, _)| n == name).map_or(0.0, |(_, w)| *w)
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

/// Morph target weights a script asked for, layered over [`MorphWeights`].
///
/// Animation owns `MorphWeights` and rewrites it whole every frame, so a
/// script that wrote there would be erased on the next evaluation. This
/// component is the script's own storage: render sync reads both and lets the
/// scripted value win per target name. `AnimationRuntimePlugin` requires it
/// beside every [`MorphTargetRef`], so a script writes its first weight in
/// place and reads it back in the same callback.
///
/// It is deliberately runtime-only -- neither serialized nor a node component.
/// Besides being live state, it doubles as the set-before-load buffer, holding
/// names that cannot be validated until the morph asset resolves.
#[derive(Debug, Default, Clone, Component)]
pub struct ScriptedMorphWeights {
    pub weights: Vec<(String, f32)>,
}

impl ScriptedMorphWeights {
    /// Set the weight for the named morph target.
    ///
    /// Unlike [`MorphWeights::set_weight`], `0.0` is stored rather than
    /// removed: a script zeroing a target is overriding whatever animation
    /// produced for it, not withdrawing its opinion.
    pub fn set_weight(&mut self, name: &str, weight: f32) {
        if let Some(entry) = self.weights.iter_mut().find(|(n, _)| n == name) {
            entry.1 = weight;
        } else {
            self.weights.push((name.to_owned(), weight));
        }
    }

    /// The weight this layer sets for `name`, or `None` when it sets none.
    pub fn get_weight(&self, name: &str) -> Option<f32> {
        self.weights.iter().find(|(n, _)| n == name).map(|(_, weight)| *weight)
    }

    pub fn is_empty(&self) -> bool {
        self.weights.is_empty()
    }
}

#[cfg(test)]
#[path = "tests/morph/mod.rs"]
mod tests;
