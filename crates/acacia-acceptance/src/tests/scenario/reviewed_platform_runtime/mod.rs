use super::*;

#[test]
fn reviewed_then_bindings_accept_exact_and_reject_mismatched_observations() {
    let exact = TargetRuntimeObservations {
        frame_count: 3,
        world_projection: projection::EXPECTED_WORLD_OBSERVATION.to_owned(),
        package_provenance: projection::EXPECTED_PACKAGE_OBSERVATION.to_owned(),
        device_provenance: projection::EXPECTED_DEVICE_OBSERVATION.to_owned(),
    };
    for assertion in [
        ReviewedPlatformRuntimeAssertion::ProbeProjection,
        ReviewedPlatformRuntimeAssertion::ProducerArtifacts,
        ReviewedPlatformRuntimeAssertion::TargetDevice,
    ] {
        verify_observations(assertion, &exact).unwrap();
    }

    let wrong = TargetRuntimeObservations {
        frame_count: 2,
        world_projection: "wrong world".to_owned(),
        package_provenance: "wrong producer".to_owned(),
        device_provenance: "wrong device".to_owned(),
    };
    assert!(
        verify_observations(ReviewedPlatformRuntimeAssertion::ProbeProjection, &wrong)
            .unwrap_err()
            .contains("observed 2")
    );
    let wrong_world_only = TargetRuntimeObservations {
        frame_count: 3,
        ..wrong.clone()
    };
    assert_eq!(
        verify_observations(ReviewedPlatformRuntimeAssertion::ProbeProjection, &wrong_world_only),
        Err("wrong world".to_owned())
    );
    assert_eq!(
        verify_observations(ReviewedPlatformRuntimeAssertion::ProducerArtifacts, &wrong),
        Err("wrong producer".to_owned())
    );
    assert_eq!(
        verify_observations(ReviewedPlatformRuntimeAssertion::TargetDevice, &wrong),
        Err("wrong device".to_owned())
    );
}
