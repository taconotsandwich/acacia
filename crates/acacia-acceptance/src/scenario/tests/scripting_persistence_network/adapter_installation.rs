use std::collections::BTreeSet;

use super::super::*;

fn loopback_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::Loopback]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

#[test]
fn runtime_and_persistence_adapters_install_scenario_owned_user_paths() {
    let (mut scope, _) = installed_scope("falling_body");
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();
    let expected_user_root = scenario_root.join("user");

    assert_eq!(
        scope.runtime_play().unwrap().user_data_root(),
        expected_user_root
    );
    assert!(scope
        .runtime_play()
        .unwrap()
        .user_data_root()
        .starts_with(&scenario_root));
    assert!(!expected_user_root.starts_with(&working_root));

    assert!(scope.teardown().unwrap().is_success());
    assert!(!scenario_root.exists());

    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::PersistenceStore]),
        ClockControl::Wall,
        RandomnessControl::None,
    );
    let (mut persistence_scope, _) = installed_scope_with_metadata("persistence_state", metadata);
    let persistence_root = install_planned_workspace(&mut persistence_scope);
    let project_root = persistence_scope
        .fixture()
        .unwrap()
        .working_root()
        .to_owned();
    let adapter = persistence_scope.persistence_store().unwrap();
    let reports = persistence_scope.installed_adapter_reports();

    assert!(adapter.storage_root().starts_with(&persistence_root));
    assert!(!adapter.storage_root().starts_with(&project_root));
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::PersistenceStore);
    assert_eq!(reports[0].filesystem_root(), project_root);
    assert_eq!(adapter.installation().clock(), InstalledClockControl::Wall);
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);
    assert_eq!(reports[0], adapter.installation());
    assert!(adapter.manager().is_ok());

    let report = persistence_scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(persistence_scope
        .persistence_store()
        .unwrap()
        .manager()
        .is_err());
    assert!(!persistence_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "persistence-store" && observation.detail == "adapter closed"
    }));
}

#[test]
fn loopback_reports_the_exact_scenario_ownership_root() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
    let expected_root = workspace.working_root().to_owned();

    scope.install_fixture(workspace).unwrap();

    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::Loopback);
    assert_eq!(reports[0].filesystem_root(), expected_root);
    assert_eq!(reports[0].clock(), InstalledClockControl::None);
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);
    assert_eq!(reports[0], scope.loopback().unwrap().installation());
    assert!(scope.loopback().unwrap().fabric().is_ok());
    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn loopback_installation_requires_a_reviewed_declaration() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);

    let error = scope.install_loopback().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("not declared"), "{error}");
    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.message.contains("loopback")
            && failure.message.contains("not declared")
    }));
}

#[test]
fn duplicate_loopback_installation_is_rejected() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    install_planned_workspace(&mut scope);

    let error = scope.install_loopback().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("installed more than once"), "{error}");
    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.message.contains("loopback")
            && failure.message.contains("installed more than once")
    }));
}

#[test]
fn loopback_teardown_closes_the_scenario_owned_fabric() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", loopback_metadata());
    let scenario_root = install_planned_workspace(&mut scope);
    assert!(scope.loopback().unwrap().fabric().is_ok());

    let report = scope.teardown().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(scope.loopback().unwrap().fabric().is_err());
    assert!(!scenario_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "loopback" && observation.detail == "adapter closed"
    }));
}

#[test]
fn loopback_installation_preserves_runtime_play_controls() {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay, ScenarioAdapter::Loopback]),
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);

    install_planned_workspace(&mut scope);

    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::RuntimePlay);
    assert_eq!(
        reports[0].clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        }
    );
    assert_eq!(reports[1].adapter(), ScenarioAdapter::Loopback);
    assert_eq!(reports[1].clock(), InstalledClockControl::None);
    assert!(scope.runtime_play().is_ok());
    assert!(scope.loopback().unwrap().fabric().is_ok());
    assert!(scope.teardown().unwrap().is_success());
}
