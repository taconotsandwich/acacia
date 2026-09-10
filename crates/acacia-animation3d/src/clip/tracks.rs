use serde::{Deserialize, Serialize};

use super::BoneTrack;
use crate::{morph::MorphTrack, pose::PoseBuffer, skeleton::Skeleton};

/// The one curve payload used by resident clips and independently loaded segments.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClipTracks {
    pub bones: Vec<BoneTrack>,
    pub morphs: Vec<MorphTrack>,
}

impl ClipTracks {
    pub(crate) fn validate(&self) -> Result<(), super::ClipStreamError> {
        let mut bones = std::collections::HashSet::new();
        let mut morphs = std::collections::HashSet::new();
        if self
            .bones
            .iter()
            .any(|track| !bones.insert(track.bone_index))
            || self
                .morphs
                .iter()
                .any(|track| track.target_name.is_empty() || !morphs.insert(&track.target_name))
        {
            return Err(super::ClipStreamError::Invalid(
                "duplicate bone or empty/duplicate morph track".into(),
            ));
        }
        Ok(())
    }
    pub(crate) fn sample(&self, time: f32, skeleton: &Skeleton, output: &mut PoseBuffer) {
        for track in &self.bones {
            let idx = track.bone_index as usize;
            let Some(transform) = output.transforms.get_mut(idx) else {
                continue;
            };
            let rest = skeleton.rest_pose.get(idx).copied().unwrap_or(*transform);
            transform.translation = if track.translations.is_empty() {
                rest.translation
            } else {
                track.translations.sample(time)
            };
            transform.rotation = if track.rotations.is_empty() {
                rest.rotation
            } else {
                track.rotations.sample(time)
            };
            transform.scale = if track.scales.is_empty() {
                rest.scale
            } else {
                track.scales.sample(time)
            };
        }
    }
}
