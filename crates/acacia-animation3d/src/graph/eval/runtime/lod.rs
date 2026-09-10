use super::GraphRuntimeState;
use crate::skeleton::{BoneTransform, Skeleton};

impl GraphRuntimeState {
    /// Reindex pose history by stable skeleton bone identity. Playback cursors,
    /// transition timers, root deltas and procedural state offsets do not change.
    pub(crate) fn set_pose_layout(&mut self, bones: &[u16], skeleton: &Skeleton) {
        if self.pose_bones.as_deref() == Some(bones) {
            return;
        }
        let old = self
            .pose_bones
            .clone()
            .unwrap_or_else(|| (0..skeleton.bone_count).collect());
        let mut indices = vec![None; skeleton.bone_count as usize];
        for (index, &bone) in old.iter().enumerate() {
            if let Some(entry) = indices.get_mut(bone as usize) {
                *entry = Some(index);
            }
        }
        let remap = |pose: &mut crate::pose::PoseBuffer| {
            pose.transforms = bones
                .iter()
                .map(|&bone| {
                    indices[bone as usize]
                        .and_then(|index| pose.transforms.get(index))
                        .copied()
                        .unwrap_or(skeleton.rest_pose[bone as usize])
                })
                .collect::<Vec<BoneTransform>>();
        };
        for pose in self
            .previous_output_pose
            .iter_mut()
            .chain(self.previous_previous_output_pose.iter_mut())
            .chain(self.state_machine_transition_poses.values_mut())
        {
            remap(pose);
        }
        for entry in self
            .inertializers
            .values_mut()
            .chain(self.motion_match_inertializers.values_mut())
        {
            if let Some(pose) = &mut entry.previous_target {
                remap(pose);
            }
            entry.inertialization.bones = bones
                .iter()
                .map(|&bone| {
                    indices[bone as usize]
                        .and_then(|index| entry.inertialization.bones.get(index))
                        .cloned()
                        .unwrap_or_default()
                })
                .collect();
        }
        self.pose_bones = Some(bones.to_vec());
    }
}
