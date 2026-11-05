use std::collections::BTreeSet;

use acacia_navigation_core::NavMesh3D;

use super::super::*;

const INPUT_CONFIG: &str = r#"

log_capacity = 8

[maps.Gameplay.actions.Jump]
type = "Button"

[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#;

const SEMANTIC_UI_DOCUMENT: &str = r#"<html><head><style>
html, body { margin: 0; width: 100px; height: 100px; position: relative; }
#button { position: absolute; left: 0; top: 0; width: 40px; height: 40px; }
</style></head><body><button id="button"></button></body></html>"#;

fn loopback_metadata() -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::Loopback]),
        ClockControl::None,
        RandomnessControl::None,
    )
}

fn input_frame_metadata(clock: ClockControl, randomness: RandomnessControl) -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::InputFrame]),
        clock,
        randomness,
    )
}

fn semantic_ui_metadata(clock: ClockControl, randomness: RandomnessControl) -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::SemanticUi]),
        clock,
        randomness,
    )
}

fn navigation_query_metadata(
    clock: ClockControl,
    randomness: RandomnessControl,
) -> ScenarioMetadata {
    metadata_with(
        BTreeSet::from([ScenarioAdapter::NavigationQuery]),
        clock,
        randomness,
    )
}

#[test]
fn navigation_query_owns_one_public_query_and_reports_no_controls() {
    let metadata = navigation_query_metadata(ClockControl::None, RandomnessControl::None);
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();

    assert!(
        scope
            .navigation_query()
            .unwrap()
            .with_query(|mesh, _| mesh.polygons().len())
            .is_err()
    );
    scope
        .navigation_query()
        .unwrap()
        .mount_mesh(NavMesh3D::new(0))
        .unwrap();
    assert_eq!(
        scope
            .navigation_query()
            .unwrap()
            .with_query(|mesh, _| mesh.polygons().len())
            .unwrap(),
        0
    );
    assert!(
        scope
            .navigation_query()
            .unwrap()
            .mount_mesh(NavMesh3D::new(0))
            .unwrap_err()
            .contains("more than one mesh")
    );
    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::NavigationQuery);
    assert_eq!(reports[0].filesystem_root(), working_root);
    assert_eq!(reports[0].clock(), InstalledClockControl::None);
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);

    let report = scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(
        scope
            .navigation_query()
            .unwrap()
            .with_query(|mesh, _| mesh.polygons().len())
            .is_err()
    );
    assert!(!scenario_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "navigation-query" && observation.detail == "adapter closed"
    }));
}

#[test]
fn navigation_query_rejects_unconsumed_clock_and_randomness_controls() {
    for (clock, randomness, expected) in [
        (
            ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
            RandomnessControl::None,
            "no clock consumer",
        ),
        (
            ClockControl::None,
            RandomnessControl::Seed(23),
            "no random-seed consumer",
        ),
    ] {
        let metadata = navigation_query_metadata(clock, randomness);
        let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
        let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
        let scenario_root = workspace.scenario_root().to_owned();

        let error = scope.install_fixture(workspace).unwrap_err();
        let report = scope.teardown().unwrap();

        assert!(error.contains(expected), "{error}");
        assert!(!report.is_success());
        assert!(report.failures().any(|failure| {
            failure.phase == ScenarioTeardownPhase::CloseAdapters
                && failure.message.contains(expected)
        }));
        assert!(!scenario_root.exists());
    }
}

#[test]
fn semantic_ui_owns_one_headless_canvas_and_reports_no_controls() {
    let metadata = semantic_ui_metadata(ClockControl::None, RandomnessControl::None);
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();

    assert!(scope.semantic_ui().unwrap().canvas().is_err());
    scope
        .semantic_ui()
        .unwrap()
        .mount_document(SEMANTIC_UI_DOCUMENT, 100, 100)
        .unwrap();
    {
        let mut canvas = scope.semantic_ui().unwrap().canvas_mut().unwrap();
        let button = canvas.node("#button").unwrap();
        assert_eq!(canvas.hit([10.0, 10.0]).unwrap(), Some(button));
        canvas.click([10.0, 10.0]).unwrap();
        assert_eq!(canvas.click_recipients().unwrap(), [button]);
    }
    assert!(
        scope
            .semantic_ui()
            .unwrap()
            .mount_document(SEMANTIC_UI_DOCUMENT, 100, 100)
            .unwrap_err()
            .contains("more than one document")
    );
    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::SemanticUi);
    assert_eq!(reports[0].filesystem_root(), working_root);
    assert_eq!(reports[0].clock(), InstalledClockControl::None);
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);

    let report = scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(scope.semantic_ui().unwrap().canvas().is_err());
    assert!(!scenario_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "semantic-ui" && observation.detail == "adapter closed"
    }));
}

#[test]
fn semantic_ui_rejects_unconsumed_clock_and_randomness_controls() {
    for (clock, randomness, expected) in [
        (
            ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
            RandomnessControl::None,
            "no clock consumer",
        ),
        (
            ClockControl::None,
            RandomnessControl::Seed(17),
            "no random-seed consumer",
        ),
    ] {
        let metadata = semantic_ui_metadata(clock, randomness);
        let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
        let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
        let scenario_root = workspace.scenario_root().to_owned();

        let error = scope.install_fixture(workspace).unwrap_err();
        let report = scope.teardown().unwrap();

        assert!(error.contains(expected), "{error}");
        assert!(!report.is_success());
        assert!(report.failures().any(|failure| {
            failure.phase == ScenarioTeardownPhase::CloseAdapters
                && failure.message.contains(expected)
        }));
        assert!(!scenario_root.exists());
    }
}

#[test]
fn input_frame_owns_configured_resource_and_fixed_clock_readback() {
    let metadata = input_frame_metadata(
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
    );
    let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();

    assert!(scope.input_frame().unwrap().resource().is_err());
    scope
        .input_frame()
        .unwrap()
        .configure_from_toml(INPUT_CONFIG)
        .unwrap();
    let resource = scope.input_frame().unwrap().resource().unwrap();
    assert!(resource.action_maps.action_id("Gameplay/Jump").is_some());
    assert_eq!(
        scope.input_frame().unwrap().delta_seconds().to_bits(),
        f64::from(1.0_f32 / 60.0).to_bits()
    );
    drop(resource);
    assert!(
        scope
            .input_frame()
            .unwrap()
            .configure_from_toml(INPUT_CONFIG)
            .unwrap_err()
            .contains("configured more than once")
    );
    let reports = scope.installed_adapter_reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].adapter(), ScenarioAdapter::InputFrame);
    assert_eq!(reports[0].filesystem_root(), working_root);
    assert_eq!(
        reports[0].clock(),
        InstalledClockControl::FixedSeconds {
            seconds_bits: (1.0_f32 / 60.0).to_bits(),
        }
    );
    assert_eq!(reports[0].randomness(), InstalledRandomnessControl::None);

    let report = scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(scope.input_frame().unwrap().resource().is_err());
    assert!(!scenario_root.exists());
    let close = report
        .phases()
        .iter()
        .find(|phase| phase.phase == ScenarioTeardownPhase::CloseAdapters)
        .unwrap();
    assert!(close.observations.iter().any(|observation| {
        observation.resource == "input-frame" && observation.detail == "adapter closed"
    }));
}

#[test]
fn input_frame_rejects_unconsumed_clock_and_randomness_controls() {
    for (clock, randomness, expected) in [
        (
            ClockControl::None,
            RandomnessControl::None,
            "requires a reviewed fixed timestep",
        ),
        (
            ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap()),
            RandomnessControl::Seed(41),
            "no random-seed consumer",
        ),
    ] {
        let metadata = input_frame_metadata(clock, randomness);
        let (mut scope, _) = installed_scope_with_metadata("falling_body", metadata);
        let workspace = FixtureWorkspace::copy_from_identity(scope.plan().fixture()).unwrap();
        let scenario_root = workspace.scenario_root().to_owned();

        let error = scope.install_fixture(workspace).unwrap_err();
        let report = scope.teardown().unwrap();

        assert!(error.contains(expected), "{error}");
        assert!(!report.is_success());
        assert!(report.failures().any(|failure| {
            failure.phase == ScenarioTeardownPhase::CloseAdapters
                && failure.message.contains(expected)
        }));
        assert!(!scenario_root.exists());
    }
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
    assert!(
        scope
            .runtime_play()
            .unwrap()
            .user_data_root()
            .starts_with(&scenario_root)
    );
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
    assert!(
        persistence_scope
            .persistence_store()
            .unwrap()
            .manager()
            .is_err()
    );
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
