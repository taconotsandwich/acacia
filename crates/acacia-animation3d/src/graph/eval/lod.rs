use super::EvalContext;
use crate::graph::node::FullBodyIKConfig;
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton3D;
use acacia_animation_core::BoneMask;
use acacia_animation_core::engine::bone_mask_from_weights;
use std::borrow::Cow;

impl EvalContext<'_> {
    /// The animator's skeleton before bone LOD; full-index data refers to it.
    pub(super) fn full_skeleton(&self) -> &Skeleton3D {
        self.sampling.lod().map_or(self.skeleton, |lod| lod.source())
    }

    /// `pose` in the layout of [`Self::full_skeleton`].
    pub(super) fn full_pose<'a>(&self, pose: &'a PoseBuffer) -> Cow<'a, PoseBuffer> {
        match self.sampling.lod() {
            None => Cow::Borrowed(pose),
            Some(lod) => {
                let mut transforms = Vec::new();
                lod.expand(&pose.transforms, &mut transforms);
                Cow::Owned(PoseBuffer { transforms })
            }
        }
    }

    pub(super) fn bone_index(&self, bone: u16) -> Option<u16> {
        match self.sampling.lod() {
            Some(lod) => lod.index(bone),
            None => (bone < self.skeleton.bone_count).then_some(bone),
        }
    }

    pub(super) fn bone_mask<'a>(&self, mask: &'a BoneMask) -> Cow<'a, BoneMask> {
        match self.sampling.lod() {
            None => Cow::Borrowed(mask),
            Some(lod) => Cow::Owned(bone_mask_from_weights(
                lod.bones()
                    .iter()
                    .map(|&bone| mask.weights().get(bone as usize).copied().unwrap_or(0.0))
                    .collect(),
            )),
        }
    }

    /// `chain` in evaluated indices. Pose bindings keep every bone a
    /// constraint names, so this fails only for a bone outside the skeleton.
    pub(super) fn bone_chain<'a>(&self, chain: &'a [u16]) -> Option<Cow<'a, [u16]>> {
        if self.sampling.lod().is_none() {
            return chain
                .iter()
                .all(|&bone| bone < self.skeleton.bone_count)
                .then_some(Cow::Borrowed(chain));
        }
        chain
            .iter()
            .map(|&bone| self.bone_index(bone))
            .collect::<Option<Vec<_>>>()
            .map(Cow::Owned)
    }

    /// `config` in evaluated indices. Pose bindings keep every effector bone,
    /// so only bones outside the skeleton and settings of culled bones drop.
    pub(super) fn full_body_config<'a>(&self, config: &'a FullBodyIKConfig) -> Cow<'a, FullBodyIKConfig> {
        if self.sampling.lod().is_none() {
            return Cow::Borrowed(config);
        }
        Cow::Owned(FullBodyIKConfig {
            effectors: config
                .effectors
                .iter()
                .filter_map(|effector| {
                    let index = self.bone_index(effector.bone_index)?;
                    let mut effector = effector.clone();
                    effector.bone_index = index;
                    Some(effector)
                })
                .collect(),
            bone_settings: config
                .bone_settings
                .iter()
                .filter_map(|setting| {
                    let index = self.bone_index(setting.bone_index)?;
                    let mut setting = setting.clone();
                    setting.bone_index = index;
                    Some(setting)
                })
                .collect(),
            solver: config.solver.clone(),
        })
    }
}
