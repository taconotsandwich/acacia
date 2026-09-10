use super::EvalContext;
use crate::graph::node::FullBodyIKConfig;
use crate::pose::BoneMask;
use std::borrow::Cow;

impl EvalContext<'_> {
    pub(super) fn bone_index(&self, bone: u16) -> Option<u16> {
        match self.sampling.lod() {
            Some(lod) => lod.index(bone),
            None => (bone < self.skeleton.bone_count).then_some(bone),
        }
    }

    pub(super) fn bone_mask<'a>(&self, mask: &'a BoneMask) -> Cow<'a, BoneMask> {
        match self.sampling.lod() {
            None => Cow::Borrowed(mask),
            Some(lod) => Cow::Owned(BoneMask {
                weights: lod
                    .bones()
                    .iter()
                    .map(|&bone| mask.weights.get(bone as usize).copied().unwrap_or(0.0))
                    .collect(),
            }),
        }
    }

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

    pub(super) fn full_body_config<'a>(
        &self,
        config: &'a FullBodyIKConfig,
    ) -> Cow<'a, FullBodyIKConfig> {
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
