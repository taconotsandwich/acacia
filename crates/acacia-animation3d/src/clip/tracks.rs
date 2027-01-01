use acacia_core::engine::ToGlam;
use acacia_curve::engine::{CurveSegmentHint, curve_sample_near};
use serde::{Deserialize, Serialize};

use super::BoneTrack;
use crate::{morph::MorphTrack, pose::PoseBuffer, skeleton::Skeleton3D};

/// The one curve payload used by resident clips and independently loaded segments.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClipTracks {
    pub bones: Vec<BoneTrack>,
    pub morphs: Vec<MorphTrack>,
}

/// The curve segments one sampler last read for a bone.
#[derive(Clone, Copy, Default)]
pub(crate) struct BoneSegments {
    translations: CurveSegmentHint,
    rotations: CurveSegmentHint,
    scales: CurveSegmentHint,
}

impl ClipTracks {
    pub(crate) fn validate(&self) -> Result<(), super::ClipStreamError> {
        let mut bones = std::collections::HashSet::new();
        let mut morphs = std::collections::HashSet::new();
        if self.bones.iter().any(|track| !bones.insert(track.bone_index))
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
    /// Sample a time no earlier read says anything about.
    pub(crate) fn sample(&self, time: f32, skeleton: &Skeleton3D, output: &mut PoseBuffer) {
        self.sample_bones(time, skeleton, output, &mut [], Some);
    }

    /// Sample through the segments the last read left in `segments`, one entry for each bone
    /// of `output`, and leave this read's. Segments another clip left cost a search each and
    /// change no value.
    pub(crate) fn sample_near(
        &self,
        time: f32,
        skeleton: &Skeleton3D,
        output: &mut PoseBuffer,
        segments: &mut Vec<BoneSegments>,
        index: impl Fn(u16) -> Option<u16>,
    ) {
        segments.resize(output.transforms.len(), BoneSegments::default());
        self.sample_bones(time, skeleton, output, segments, index);
    }

    fn sample_bones(
        &self,
        time: f32,
        skeleton: &Skeleton3D,
        output: &mut PoseBuffer,
        segments: &mut [BoneSegments],
        index: impl Fn(u16) -> Option<u16>,
    ) {
        for track in &self.bones {
            let Some(idx) = index(track.bone_index).map(usize::from) else {
                continue;
            };
            let Some(transform) = output.transforms.get_mut(idx) else {
                continue;
            };
            let rest = skeleton.rest_pose.get(idx).copied().unwrap_or(*transform);
            let mut unknown = BoneSegments::default();
            let near = segments.get_mut(idx).unwrap_or(&mut unknown);
            transform.translation = if track.translations.is_empty() {
                rest.translation
            } else {
                curve_sample_near(&track.translations, time, &mut near.translations).to_glam()
            };
            transform.rotation = if track.rotations.is_empty() {
                rest.rotation
            } else {
                curve_sample_near(&track.rotations, time, &mut near.rotations).to_glam()
            };
            transform.scale = if track.scales.is_empty() {
                rest.scale
            } else {
                curve_sample_near(&track.scales, time, &mut near.scales).to_glam()
            };
        }
    }
}
