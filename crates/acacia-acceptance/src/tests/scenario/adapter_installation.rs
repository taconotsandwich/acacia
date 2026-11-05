use std::{cell::Cell, collections::BTreeSet, rc::Rc};

use acacia_node::{parse_node_file, read_node_file};

use super::*;

fn asset_server_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

#[test]
fn runtime_play_installs_declared_timestep_before_enter() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let adapter = scope.runtime_play().unwrap();

    assert_eq!(
        adapter.installation().clock().fixed_seconds(),
        Some(1.0_f32 / 60.0)
    );
    assert_eq!(
        adapter.installation().randomness(),
        InstalledRandomnessControl::None
    );
}

#[test]
fn runtime_play_reports_backend_timestep_readback() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);
    let reports = scope.installed_adapter_reports();

    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::RuntimePlay);
    assert_eq!(
        reports[0].clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        }
    );
    assert_eq!(reports[0], scope.runtime_play().unwrap().installation());
}

#[test]
fn identical_installed_timestep_reproduces_runtime_observations() {
    let (mut first, _) = installed_scope("falling_body");
    let (mut second, _) = installed_scope("falling_body");
    let first_root = install_planned_workspace(&mut first);
    let second_root = install_planned_workspace(&mut second);
    assert_ne!(first_root, second_root);

    let first_world = parse_node_file(
        &read_node_file(
            &first
                .fixture()
                .unwrap()
                .working_root()
                .join("assets/worlds/main.acacia"),
        )
        .unwrap(),
    )
    .unwrap();
    let second_world = parse_node_file(
        &read_node_file(
            &second
                .fixture()
                .unwrap()
                .working_root()
                .join("assets/worlds/main.acacia"),
        )
        .unwrap(),
    )
    .unwrap();

    first
        .runtime_play_mut()
        .unwrap()
        .enter(&first_world)
        .unwrap();
    second
        .runtime_play_mut()
        .unwrap()
        .enter(&second_world)
        .unwrap();
    first.runtime_play_mut().unwrap().step(30).unwrap();
    second.runtime_play_mut().unwrap().step(30).unwrap();

    let first_observation = first.runtime_play().unwrap().snapshot().unwrap();
    let second_observation = second.runtime_play().unwrap().snapshot().unwrap();
    assert_eq!(first_observation, second_observation);

    assert!(first.teardown().unwrap().is_success());
    assert!(second.teardown().unwrap().is_success());
}

#[test]
fn runtime_play_reports_and_uses_the_exact_fixture_root() {
    let (mut scope, _) = installed_scope("falling_body");
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
    let expected_root = workspace.working_root().to_owned();

    scope.install_fixture(workspace).unwrap();

    let installation = scope.runtime_play().unwrap().installation();
    assert_eq!(installation.filesystem_root(), expected_root);
}

#[test]
fn asset_server_reports_the_exact_scenario_filesystem_root() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", asset_server_metadata());
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
    let expected_root = workspace.working_root().to_owned();

    scope.install_fixture(workspace).unwrap();

    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::AssetServer);
    assert_eq!(reports[0].filesystem_root(), expected_root);
    assert_eq!(reports[0].clock(), InstalledClockControl::None);
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);
    assert_eq!(reports[0], scope.asset_server().unwrap().installation());
    assert!(scope.asset_server().unwrap().server().is_ok());
    assert!(scope.teardown().unwrap().is_success());

    let (mut constructed, _) = installed_constructed_scope_with_metadata(asset_server_metadata());
    constructed.install_constructed_workspace().unwrap();
    let (constructed_root, constructed_scenario_root) = constructed.workspace_paths().unwrap();
    let constructed_root = constructed_root.to_owned();
    let constructed_scenario_root = constructed_scenario_root.to_owned();
    assert_eq!(
        constructed
            .asset_server()
            .unwrap()
            .installation()
            .filesystem_root(),
        constructed_root
    );
    assert!(constructed.fixture().is_none());
    let report = constructed.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!constructed_scenario_root.exists());
    assert!(report.phases().iter().any(|phase| {
        phase.phase == ScenarioTeardownPhase::RemoveWorkspace
            && phase.observations.iter().any(|observation| {
                observation.resource == "constructed-workspace"
                    && observation.detail.starts_with("removed ")
            })
    }));
}

#[test]
fn asset_servers_are_isolated_to_their_scenario_roots() {
    let (mut first, _) = installed_scope_with_metadata("falling_body", asset_server_metadata());
    let (mut second, _) = installed_scope_with_metadata("falling_body", asset_server_metadata());
    let first_workspace = FixtureWorkspace::copy_from_identity(first.plan().fixture()).unwrap();
    let second_workspace = FixtureWorkspace::copy_from_identity(second.plan().fixture()).unwrap();
    let first_root = first_workspace.working_root().to_owned();
    let second_root = second_workspace.working_root().to_owned();
    assert_ne!(first_root, second_root);

    first.install_fixture(first_workspace).unwrap();
    second.install_fixture(second_workspace).unwrap();

    assert_eq!(
        first
            .asset_server()
            .unwrap()
            .installation()
            .filesystem_root(),
        first_root
    );
    assert_eq!(
        second
            .asset_server()
            .unwrap()
            .installation()
            .filesystem_root(),
        second_root
    );
    assert!(first.asset_server().unwrap().server().is_ok());
    assert!(second.asset_server().unwrap().server().is_ok());
    assert!(first.teardown().unwrap().is_success());
    assert!(second.teardown().unwrap().is_success());
}

#[test]
fn asset_server_installation_requires_a_reviewed_declaration() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);

    let error = scope.install_asset_server().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("not declared"), "{error}");
    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.message.contains("asset-server")
            && failure.message.contains("not declared")
    }));
}

#[test]
fn duplicate_asset_server_installation_is_rejected() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", asset_server_metadata());
    install_planned_workspace(&mut scope);

    let error = scope.install_asset_server().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("installed more than once"), "{error}");
    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.message.contains("asset-server")
            && failure.message.contains("installed more than once")
    }));
}

#[test]
fn asset_server_teardown_closes_the_owned_runtime_before_workspace_removal() {
    let (mut scope, _) = installed_scope_with_metadata("falling_body", asset_server_metadata());
    let scenario_root = install_planned_workspace(&mut scope);
    assert!(scope.asset_server().unwrap().server().is_ok());

    let report = scope.teardown().unwrap();

    assert!(report.is_success(), "{report}");
    assert!(scope.asset_server().unwrap().server().is_err());
    assert!(!scenario_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "asset-server" && observation.detail == "adapter closed"
    }));
}

#[test]
fn failed_adapter_close_blocks_workspace_removal_in_the_qualifying_report() {
    let (mut scope, _) = installed_scope("falling_body");
    let scenario_root = install_planned_workspace(&mut scope);
    let attempts = Rc::new(Cell::new(0_u32));
    let close_attempts = Rc::clone(&attempts);
    scope
        .cleanup_resources
        .register("injected-close-failure", move || {
            let attempt = close_attempts.get() + 1;
            close_attempts.set(attempt);
            if attempt == 1 {
                Err("injected adapter close failure".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap();

    let report = scope.teardown().unwrap();

    assert!(!report.is_success());
    assert!(scenario_root.exists());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::RemoveWorkspace
            && failure.message.contains("every adapter resource is closed")
    }));
    drop(scope);
    assert_eq!(attempts.get(), 2);
    assert!(!scenario_root.exists());
}

#[test]
fn asset_server_installation_preserves_runtime_play_controls() {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay, ScenarioAdapter::AssetServer]),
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
    assert_eq!(reports[1].adapter(), ScenarioAdapter::AssetServer);
    assert_eq!(reports[1].clock(), InstalledClockControl::None);
    assert!(scope.runtime_play().is_ok());
    assert!(scope.asset_server().unwrap().server().is_ok());
    assert!(scope.teardown().unwrap().is_success());
}

#[test]
fn declared_timestep_with_default_backend_fails_installation() {
    let (scope, _) = installed_scope("falling_body");
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
    let adapter = RuntimePlayAdapter::unconfigured_for_test(
        workspace.working_root(),
        workspace.scenario_root(),
    );
    let expected = ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap());

    let error = adapter
        .verify_declared_clock_for_test(expected)
        .unwrap_err();

    assert!(error.contains("reported clock control None"));
    assert!(error.contains("timestep:1/60"));
}

#[test]
fn declared_adapter_without_installation_cannot_pass() {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);

    let report = scope.teardown().unwrap();

    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure.phase == ScenarioTeardownPhase::CloseAdapters
            && failure.message.contains("missing=[\"asset-server\"]")
    }));
}

#[test]
fn undeclared_adapter_installation_is_rejected() {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::AssetServer]),
        ClockControl::None,
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    install_planned_workspace(&mut scope);

    let error = scope.install_runtime_play().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("not declared"));
    assert!(!report.is_success());
    assert!(
        report
            .failures()
            .any(|failure| failure.message.contains("not declared"))
    );
}

#[test]
fn duplicate_adapter_installation_is_rejected() {
    let (mut scope, _) = installed_scope("falling_body");
    install_planned_workspace(&mut scope);

    let error = scope.install_runtime_play().unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("installed more than once"));
    assert!(!report.is_success());
    assert!(
        report
            .failures()
            .any(|failure| failure.message.contains("installed more than once"))
    );
}

#[test]
fn declared_seed_without_a_consuming_adapter_fails() {
    let metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::Seed(7),
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();

    let error = scope.install_fixture(workspace).unwrap_err();
    let report = scope.teardown().unwrap();

    assert!(error.contains("no random-seed control or seed readback"));
    assert!(error.contains("reviewed seed `7`"));
    assert!(!report.is_success());
    assert!(report.failures().any(|failure| {
        failure
            .message
            .contains("reviewed seed `7` was not observed from any installed adapter")
    }));
}
