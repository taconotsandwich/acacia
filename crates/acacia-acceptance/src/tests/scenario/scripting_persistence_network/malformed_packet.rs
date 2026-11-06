use std::collections::BTreeSet;

use super::super::*;
use crate::scenario::{NetworkHealthProjection, qualify_malformed_packet_counter_atomicity};

fn loopback_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::Loopback]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

#[test]
fn public_wire_boundary_counts_one_decode_failure_without_mutation() {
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
    let observation = session
        .inject_malformed_replication_payload_once(&[0xff])
        .unwrap();

    qualify_malformed_packet_counter_atomicity(&observation).unwrap();
    assert_eq!(session.ordered_pump_pairs(), 4);
    drop(session);
    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn malformed_injection_rejects_an_empty_payload_before_using_the_action() {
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
    let error = session
        .inject_malformed_replication_payload_once(&[])
        .unwrap_err();
    assert!(error.contains("non-empty truncated payload"), "{error}");
    let observation = session
        .inject_malformed_replication_payload_once(&[0xff])
        .unwrap();

    qualify_malformed_packet_counter_atomicity(&observation).unwrap();
    drop(session);
    assert!(scope.teardown().unwrap().is_success());
}
