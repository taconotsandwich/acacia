use super::artifact::{ManagedTeardownArtifact, ManagedWorkerArtifact, ManagedWorkerResult};
use crate::{ObservationUnit, ObservationValue};

const REVIEWED_TEARDOWN_ORDER: &str =
    "managed session teardown completes before fixture workspace removal";

pub(in crate::scenario) struct ManagedLifecycleObservation {
    trace: Vec<String>,
    attachment_count_after_first_update: usize,
    entity_alive_after_second_update: bool,
    attachment_alive_after_second_update: bool,
    teardown: ManagedTeardownArtifact,
}

pub(in crate::scenario) fn observe(
    artifact: &ManagedWorkerArtifact,
) -> Result<ManagedLifecycleObservation, String> {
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

pub(in crate::scenario) fn observations(
    observation: &ManagedLifecycleObservation,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    let final_attachment_count = usize::from(observation.attachment_alive_after_second_update);
    let consumed = observation
        .attachment_count_after_first_update
        .saturating_sub(final_attachment_count);
    let teardown_order = if !observation.entity_alive_after_second_update
        && !observation.attachment_alive_after_second_update
        && observation.teardown.detached_scripts == 0
        && observation.teardown.clean()
    {
        REVIEWED_TEARDOWN_ORDER.to_owned()
    } else {
        format!(
            "entity-alive-after-frame-two={}; attachment-alive-after-frame-two={}; teardown={:?}",
            observation.entity_alive_after_second_update,
            observation.attachment_alive_after_second_update,
            observation.teardown
        )
    };
    vec![
        (
            "lifecycle.trace",
            ObservationUnit::Unitless,
            ObservationValue::Text(observation.trace.join(", ")),
        ),
        (
            "attachment.consumed-count",
            ObservationUnit::Count,
            ObservationValue::U64(consumed as u64),
        ),
        (
            "teardown.order",
            ObservationUnit::Unitless,
            ObservationValue::Text(teardown_order),
        ),
    ]
}
