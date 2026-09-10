use super::*;
use crate::skeleton::SkeletonLod;

/// Rebind only the retained targets and the source ancestors needed to compute
/// their model rotations. The corrections are compiled once against the full
/// skeletons; projection never recalculates them against a different rest pose.
impl RetargetMap {
    pub(crate) fn project_lod(
        &self,
        source: &Skeleton,
        target: &SkeletonLod,
    ) -> Result<(SkeletonLod, Self), RetargetError> {
        self.validate_skeletons(source, target.source())?;
        let source_lod = SkeletonLod::compile(
            source,
            self.bones
                .iter()
                .filter(|bone| target.index(bone.target).is_some())
                .map(|bone| bone.source),
        )
        .map_err(|error| RetargetError::InvalidMap(error.to_string()))?;
        let mut map = self.clone();
        map.bones = self
            .bones
            .iter()
            .filter_map(|bone| {
                let target = target.index(bone.target)?;
                let mut bone = bone.clone();
                bone.target = target;
                bone.source = source_lod.index(bone.source).unwrap();
                Some(bone)
            })
            .collect();
        map.source_bone_count = source_lod.skeleton().bone_count;
        map.target_bone_count = target.skeleton().bone_count;
        map.source_signature = validation::skeleton_signature(source_lod.skeleton());
        map.target_signature = validation::skeleton_signature(target.skeleton());
        // Root motion belongs to the original clip binding, not to pose LOD.
        map.root_motion = None;
        Ok((source_lod, map))
    }
}
