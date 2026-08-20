
use std::collections::BTreeMap;

use super::*;

#[test]
fn reviewed_then_bindings_cover_each_catalog_observation_once() {
    let observations = TargetRuntimeObservations {
        frame_count: 2,
        world_projection: "wrong world".to_owned(),
        package_provenance: "wrong producer".to_owned(),
        device_provenance: "wrong device".to_owned(),
    };
    let actual = [
        ReviewedPlatformRuntimeAssertion::ProbeProjection,
        ReviewedPlatformRuntimeAssertion::ProducerArtifacts,
        ReviewedPlatformRuntimeAssertion::TargetDevice,
    ]
    .into_iter()
    .flat_map(|assertion| projected_observations(assertion, &observations))
    .map(|(id, unit, value)| (id.to_owned(), (unit, value)))
    .collect::<BTreeMap<_, _>>();

    assert_eq!(
        actual,
        BTreeMap::from([
            (
                "target-probe.device-provenance".to_owned(),
                (
                    ObservationUnit::Unitless,
                    ObservationValue::Text("wrong device".to_owned()),
                ),
            ),
            (
                "target-probe.frame-count".to_owned(),
                (ObservationUnit::Count, ObservationValue::U64(2)),
            ),
            (
                "target-probe.package-provenance".to_owned(),
                (
                    ObservationUnit::Unitless,
                    ObservationValue::Text("wrong producer".to_owned()),
                ),
            ),
            (
                "target-probe.world-projection".to_owned(),
                (
                    ObservationUnit::Unitless,
                    ObservationValue::Text("wrong world".to_owned()),
                ),
            ),
        ])
    );
}
