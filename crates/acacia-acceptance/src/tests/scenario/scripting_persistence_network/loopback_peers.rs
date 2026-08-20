use std::collections::BTreeSet;

use super::super::*;
use crate::scenario::{LoopbackCloseStep, LoopbackSetupTransition, NetworkHealthProjection};

fn loopback_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::Loopback]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

fn start_replication(scope: &mut ScenarioScope) {
    install_planned_workspace(scope);
    scope
        .loopback()
        .unwrap()
        .start_health_replication(NetworkHealthProjection {
            current: 100,
            maximum: 100,
        })
        .unwrap();
}

#[test]
fn loopback_peers_establish_the_baseline_in_three_exact_pairs() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    start_replication(&mut scope);

    {
        let session = scope.loopback().unwrap().replication().unwrap();
        assert_eq!(
            session.setup_trace(),
            [
                LoopbackSetupTransition::ClientDialProcessed,
                LoopbackSetupTransition::InitialSnapshotApplied,
                LoopbackSetupTransition::BaselineAcknowledged,
            ]
        );
        assert_eq!(session.ordered_pump_pairs(), 3);
        let projection = session.state_projection().unwrap();
        assert_eq!(projection.server_entity_count, 1);
        assert_eq!(projection.client_entity_count, 1);
        assert_eq!(projection.server_registry_count, 1);
        assert_eq!(projection.client_peer_count, 1);
        assert_eq!(projection.client_mapping_count, 1);
        assert!(projection.client_peer.is_some());
        assert!(projection.mapped_network_id.is_some());
        assert!(projection.mapped_client_entity.is_some());
        assert_eq!(
            projection.health,
            Some(NetworkHealthProjection {
                current: 100,
                maximum: 100,
            })
        );
        assert_ne!(projection.client_last_received_tick, 0);
        assert_eq!(
            projection.client_last_received_tick,
            projection.client_last_acked_tick
        );
        assert_eq!(projection.server_pending_records, 0);
    }

    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn loopback_replication_peers_can_only_start_once() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    start_replication(&mut scope);

    let error = scope
        .loopback()
        .unwrap()
        .start_health_replication(NetworkHealthProjection {
            current: 100,
            maximum: 100,
        })
        .unwrap_err();

    assert!(error.contains("started more than once"), "{error}");
    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn loopback_teardown_shuts_down_both_apps_before_dropping_the_fabric() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    start_replication(&mut scope);

    let report = scope.teardown().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(scope.loopback().unwrap().replication().is_err());
    assert!(scope.loopback().unwrap().fabric().is_err());
    assert_eq!(
        scope.loopback().unwrap().close_trace().unwrap(),
        [
            LoopbackCloseStep::ClientAppShutdown,
            LoopbackCloseStep::ServerAppShutdown,
            LoopbackCloseStep::FabricDropped,
        ]
    );
}

#[test]
fn fixed_loopback_addresses_are_isolated_by_scenario_fabric() {
    let (mut first, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    let (mut second, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    start_replication(&mut first);
    start_replication(&mut second);

    let first_projection = first
        .loopback()
        .unwrap()
        .replication()
        .unwrap()
        .state_projection()
        .unwrap();
    let second_projection = second
        .loopback()
        .unwrap()
        .replication()
        .unwrap()
        .state_projection()
        .unwrap();

    assert_eq!(first_projection.client_mapping_count, 1);
    assert_eq!(second_projection.client_mapping_count, 1);
    assert_eq!(first_projection.client_entity_count, 1);
    assert_eq!(second_projection.client_entity_count, 1);
    assert!(first.teardown().unwrap().is_success());
    assert!(second.teardown().unwrap().is_success());
}
