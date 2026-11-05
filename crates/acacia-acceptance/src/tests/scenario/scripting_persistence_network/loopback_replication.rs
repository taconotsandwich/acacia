use std::collections::BTreeSet;

use super::super::*;
use crate::scenario::{
    ExpectedOnePumpReplication, NetworkHealthProjection, qualify_one_pump_replication,
};

fn loopback_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::Loopback]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

#[test]
fn one_ordered_loopback_pair_applies_one_exact_health_delta() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    install_planned_workspace(&mut scope);
    scope
        .loopback()
        .unwrap()
        .start_health_replication(NetworkHealthProjection {
            current: 100,
            maximum: 100,
        })
        .unwrap();

    let mut session = scope.loopback().unwrap().replication_mut().unwrap();
    let health_component_type_id = session.health_component_type_id();
    let observation = session.replicate_health_once(50).unwrap();

    qualify_one_pump_replication(
        &observation,
        ExpectedOnePumpReplication {
            health: NetworkHealthProjection {
                current: 50,
                maximum: 100,
            },
            health_component_type_id,
        },
    )
    .unwrap();
    assert_eq!(session.ordered_pump_pairs(), 4);
    drop(session);
    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn one_replication_session_rejects_a_second_reviewed_action() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    install_planned_workspace(&mut scope);
    scope
        .loopback()
        .unwrap()
        .start_health_replication(NetworkHealthProjection {
            current: 100,
            maximum: 100,
        })
        .unwrap();

    let mut session = scope.loopback().unwrap().replication_mut().unwrap();
    session.replicate_health_once(50).unwrap();
    let error = session.replicate_health_once(25).unwrap_err();

    assert!(error.contains("one reviewed action"), "{error}");
    drop(session);
    assert!(scope.teardown().unwrap().is_success());
}
