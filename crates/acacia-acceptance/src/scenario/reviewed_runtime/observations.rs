use crate::AcceptanceWorld;

use super::{
    LifecycleState, ReviewedRuntimeAssertion, RuntimeResult, require_frame, reviewed_runtime_projection,
    validate_core_root_projection,
};

impl AcceptanceWorld {
    pub(super) fn verify_reviewed_runtime_assertion(&self, assertion: ReviewedRuntimeAssertion) -> Result<(), String> {
        let result = self
            .reviewed_runtime
            .result
            .as_ref()
            .ok_or_else(|| "reviewed runtime Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedRuntimeAssertion::SmokeProjection, RuntimeResult::Smoke(projection)) => {
                validate_core_root_projection(projection)
            }
            (ReviewedRuntimeAssertion::FixtureUnchanged, _) => self
                .reviewed_runtime
                .source_identity
                .as_ref()
                .ok_or_else(|| "reviewed runtime source identity is absent".to_owned())?
                .validate_current_source()
                .map_err(|error| error.to_string()),
            (ReviewedRuntimeAssertion::ResetFrame, RuntimeResult::Reset { fresh_frame, .. }) => {
                require_frame(*fresh_frame, 0)
            }
            (ReviewedRuntimeAssertion::ResetProjection, RuntimeResult::Reset { authored, fresh, .. }) => {
                if fresh != authored {
                    return Err("fresh FallingBody public projection differs from reviewed authored state".to_owned());
                }
                Ok(())
            }
            (
                ReviewedRuntimeAssertion::ResetPriorAbsent,
                RuntimeResult::Reset {
                    authored, prior, fresh, ..
                },
            ) => {
                if prior.transform().position_bits() == authored.transform().position_bits()
                    || fresh.transform().position_bits() != authored.transform().position_bits()
                {
                    return Err("fresh session does not exclude the prior frame-60 position projection".to_owned());
                }
                Ok(())
            }
            (ReviewedRuntimeAssertion::LifecycleSequence, RuntimeResult::Lifecycle { sequence, .. }) => {
                if sequence
                    != &[
                        LifecycleState::Inactive,
                        LifecycleState::Active(0),
                        LifecycleState::Active(3),
                        LifecycleState::Inactive,
                    ]
                {
                    return Err(format!(
                        "runtime lifecycle state sequence differs from review: {sequence:?}"
                    ));
                }
                Ok(())
            }
            (ReviewedRuntimeAssertion::LifecycleFrameThree, RuntimeResult::Lifecycle { frame_three, .. }) => {
                if frame_three != &reviewed_runtime_projection()? {
                    return Err("frame-three projection differs from the reviewed public projection".to_owned());
                }
                Ok(())
            }
            (ReviewedRuntimeAssertion::FramePartitionProjection, RuntimeResult::FramePartition(partition)) => {
                partition.validate_equal_frame_sixty_projection()
            }
            (ReviewedRuntimeAssertion::FramePartitionNonVacuous, RuntimeResult::FramePartition(partition)) => {
                let changed = partition.non_authored_transform_count();
                if changed != 2 {
                    return Err(format!(
                        "only {changed} frame-sixty projections differ from the authored transform"
                    ));
                }
                Ok(())
            }
            (ReviewedRuntimeAssertion::ZeroGravityTransform, RuntimeResult::ZeroGravity { authored, runtime }) => {
                if runtime != authored {
                    return Err("zero-gravity runtime transform differs from reviewed authored bits".to_owned());
                }
                Ok(())
            }
            (assertion, result) => Err(format!(
                "reviewed runtime assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }
}
