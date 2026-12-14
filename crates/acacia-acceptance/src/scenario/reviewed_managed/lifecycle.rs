use super::ReviewedManagedAssertion;
use super::artifact::{ManagedTeardownArtifact, ManagedWorkerArtifact, ManagedWorkerResult};

const EXPECTED_LIFECYCLE_TRACE: &str = "Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy";

pub(in crate::scenario) struct ManagedLifecycleObservation {
    trace: Vec<String>,
    attachment_count_after_first_update: usize,
    entity_alive_after_second_update: bool,
    attachment_alive_after_second_update: bool,
    teardown: ManagedTeardownArtifact,
}

pub(in crate::scenario) fn observe(artifact: &ManagedWorkerArtifact) -> Result<ManagedLifecycleObservation, String> {
    let ManagedWorkerResult::Lifecycle {
        trace,
        attachment_count_after_first_update,
        entity_alive_after_second_update,
        attachment_alive_after_second_update,
    } = &artifact.result
    else {
        return Err("managed lifecycle worker returned another result kind".to_owned());
    };
    Ok(ManagedLifecycleObservation {
        trace: trace.clone(),
        attachment_count_after_first_update: *attachment_count_after_first_update,
        entity_alive_after_second_update: *entity_alive_after_second_update,
        attachment_alive_after_second_update: *attachment_alive_after_second_update,
        teardown: artifact.teardown.clone(),
    })
}

pub(in crate::scenario) fn verify(
    observation: &ManagedLifecycleObservation,
    assertion: ReviewedManagedAssertion,
) -> Result<(), String> {
    match assertion {
        ReviewedManagedAssertion::LifecycleTrace => {
            let trace = observation.trace.join(", ");
            if trace == EXPECTED_LIFECYCLE_TRACE {
                Ok(())
            } else {
                Err(format!(
                    "managed lifecycle trace `{trace}` is not `{EXPECTED_LIFECYCLE_TRACE}`"
                ))
            }
        }
        ReviewedManagedAssertion::AttachmentConsumed => {
            let final_attachment_count = usize::from(observation.attachment_alive_after_second_update);
            let consumed = observation
                .attachment_count_after_first_update
                .saturating_sub(final_attachment_count);
            if consumed == 1 {
                Ok(())
            } else {
                Err(format!(
                    "expected 1 consumed attachment across managed lifecycle, observed {consumed}"
                ))
            }
        }
        ReviewedManagedAssertion::TeardownOrder => {
            if !observation.entity_alive_after_second_update
                && !observation.attachment_alive_after_second_update
                && observation.teardown.detached_scripts == 0
                && observation.teardown.clean()
            {
                Ok(())
            } else {
                Err(format!(
                    "managed teardown order check failed: entity-alive-after-frame-two={}; \
                     attachment-alive-after-frame-two={}; teardown={:?}",
                    observation.entity_alive_after_second_update,
                    observation.attachment_alive_after_second_update,
                    observation.teardown
                ))
            }
        }
        other => Err(format!("managed lifecycle cannot verify {other:?}")),
    }
}
