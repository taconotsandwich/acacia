use crate::{AcceptanceWorld, ObservationUnit, ObservationValue};

use super::{
    LifecycleState, ReviewedRuntimeAssertion, RuntimeResult, require_frame,
    reviewed_runtime_projection, validate_core_root_projection,
};

impl AcceptanceWorld {
    pub(super) fn reviewed_runtime_observations(
        &self,
        assertion: ReviewedRuntimeAssertion,
    ) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
        let result = self
            .reviewed_runtime
            .result
            .as_ref()
            .ok_or_else(|| "reviewed runtime Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedRuntimeAssertion::SmokeProjection, RuntimeResult::Smoke(projection)) => {
                validate_core_root_projection(projection)?;
                Ok(vec![
                    (
                        "snapshot.world-name",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(projection.world_name().to_owned()),
                    ),
                    (
                        "snapshot.root-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(projection.roots().len() as u64),
                    ),
                    (
                        "snapshot.root-name",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(projection.roots()[0].name().to_owned()),
                    ),
                ])
            }
            (ReviewedRuntimeAssertion::FixtureUnchanged, _) => {
                self.reviewed_runtime
                    .source_identity
                    .as_ref()
                    .ok_or_else(|| "reviewed runtime source identity is absent".to_owned())?
                    .validate_current_source()
                    .map_err(|error| error.to_string())?;
                Ok(vec![(
                    "fixture.source-digest",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "equals the captured pre-run fixture source digest".to_owned(),
                    ),
                )])
            }
            (ReviewedRuntimeAssertion::ResetFrame, RuntimeResult::Reset { fresh_frame, .. }) => {
                require_frame(*fresh_frame, 0)?;
                Ok(vec![(
                    "fresh-session.frame",
                    ObservationUnit::Frames,
                    ObservationValue::U64(*fresh_frame),
                )])
            }
            (
                ReviewedRuntimeAssertion::ResetProjection,
                RuntimeResult::Reset {
                    authored, fresh, ..
                },
            ) => {
                if fresh != authored {
                    return Err(
                        "fresh FallingBody public projection differs from reviewed authored state"
                            .to_owned(),
                    );
                }
                Ok(vec![(
                    "fresh-session.node-projection",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "exact reviewed authored FallingBody public node projection".to_owned(),
                    ),
                )])
            }
            (
                ReviewedRuntimeAssertion::ResetPriorAbsent,
                RuntimeResult::Reset {
                    authored,
                    prior,
                    fresh,
                    ..
                },
            ) => {
                if prior.transform().position_bits() == authored.transform().position_bits()
                    || fresh.transform().position_bits() != authored.transform().position_bits()
                {
                    return Err(
                        "fresh session does not exclude the prior frame-60 position projection"
                            .to_owned(),
                    );
                }
                Ok(vec![(
                    "fresh-session.prior-frame-sixty-position",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "the prior session's changed frame-60 FallingBody position projection is absent from the fresh public node projection".to_owned(),
                    ),
                )])
            }
            (
                ReviewedRuntimeAssertion::LifecycleSequence,
                RuntimeResult::Lifecycle { sequence, .. },
            ) => {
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
                Ok(vec![(
                    "play-state.sequence",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "inactive, active(frame=0), active(frame=3), inactive".to_owned(),
                    ),
                )])
            }
            (
                ReviewedRuntimeAssertion::LifecycleFrameThree,
                RuntimeResult::Lifecycle { frame_three, .. },
            ) => {
                if frame_three != &reviewed_runtime_projection()? {
                    return Err(
                        "frame-three projection differs from the reviewed public projection"
                            .to_owned(),
                    );
                }
                Ok(vec![(
                    "frame-three.projection",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "exact reviewed frame-three public projection".to_owned(),
                    ),
                )])
            }
            (
                ReviewedRuntimeAssertion::FramePartitionProjection,
                RuntimeResult::FramePartition(partition),
            ) => {
                partition.validate_equal_frame_sixty_projection()?;
                Ok(vec![(
                    "frame-sixty.projection-bits",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "single-60-frame and partitioned-30-plus-30 canonical projections are bit-identical".to_owned(),
                    ),
                )])
            }
            (
                ReviewedRuntimeAssertion::FramePartitionNonVacuous,
                RuntimeResult::FramePartition(partition),
            ) => {
                let changed = partition.non_authored_transform_count();
                if changed != 2 {
                    return Err(format!(
                        "only {changed} frame-sixty projections differ from the authored transform"
                    ));
                }
                Ok(vec![(
                    "frame-sixty.non-authored-transform-count",
                    ObservationUnit::Count,
                    ObservationValue::U64(changed),
                )])
            }
            (
                ReviewedRuntimeAssertion::ZeroGravityTransform,
                RuntimeResult::ZeroGravity { authored, runtime },
            ) => {
                if runtime != authored {
                    return Err(
                        "zero-gravity runtime transform differs from reviewed authored bits"
                            .to_owned(),
                    );
                }
                Ok(vec![
                    (
                        "transform.position-bits",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(
                            "bit-identical to reviewed authored position".to_owned(),
                        ),
                    ),
                    (
                        "transform.rotation-bits",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(
                            "bit-identical to reviewed authored rotation".to_owned(),
                        ),
                    ),
                    (
                        "transform.scale-bits",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(
                            "bit-identical to reviewed authored scale".to_owned(),
                        ),
                    ),
                ])
            }
            (assertion, result) => Err(format!(
                "reviewed runtime assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }
}
