use super::{
    contained::{require_contained_helper_passes, require_helper_marker},
    *,
};
use crate::{
    AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeLease, ProcessContainmentGuarantee,
    ReviewedCliAssertion, host_probe::runner_capability,
};

const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_REVIEWED_CLI_HELPER";
const INVALID_BUILD_HELPER_TEST: &str = "scenario::tests::reviewed_cli::reviewed_invalid_build_subprocess_helper";
const DIAMOND_HELPER_TEST: &str = "scenario::tests::reviewed_cli::reviewed_package_diamond_subprocess_helper";
const CYCLE_HELPER_TEST: &str = "scenario::tests::reviewed_cli::reviewed_package_cycle_subprocess_helper";

#[test]
fn reviewed_invalid_build_driver_executes_both_outline_rows() {
    require_contained_helper_passes(INVALID_BUILD_HELPER_TEST, HELPER_ENV, "reviewed invalid build driver");
}

#[test]
fn reviewed_package_driver_records_diamond_product_observations() {
    require_contained_helper_passes(DIAMOND_HELPER_TEST, HELPER_ENV, "reviewed package diamond driver");
}

#[test]
fn reviewed_package_driver_records_cycle_product_observations() {
    require_contained_helper_passes(CYCLE_HELPER_TEST, HELPER_ENV, "reviewed package cycle driver");
}

#[test]
#[ignore = "subprocess helper"]
fn reviewed_invalid_build_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    for (target, profile, error_class, error_message) in [
        (
            "switch-2",
            "release",
            "unknown-platform",
            "unknown target platform 'switch-2'. Valid targets: windows, linux, macos, steamos, \
             fedora, ubuntu, android, ios, ios-sim, web, bare",
        ),
        (
            "web",
            "shipping",
            "unknown-profile",
            "unknown profile 'shipping'. Valid profiles: dev, release",
        ),
    ] {
        let mut world = reviewed_cli_world("build-invalid-request-001", "c11_platform_build");
        world.prepare_reviewed_cli().unwrap();
        world.execute_reviewed_invalid_build(target, profile).unwrap();
        world
            .record_reviewed_build_rejection(error_class, error_message)
            .unwrap();
        world
            .record_reviewed_cli(ReviewedCliAssertion::InvalidInventories)
            .unwrap();
        world
            .record_reviewed_cli(ReviewedCliAssertion::InvalidPublication)
            .unwrap();
        assert!(world.scope.complete().unwrap().is_success());
    }
}

#[test]
#[ignore = "subprocess helper"]
fn reviewed_package_diamond_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    let mut world = reviewed_cli_world("package-diamond-resolution-001", "c11_package_registry");
    world.prepare_reviewed_cli().unwrap();
    world.execute_reviewed_package().unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::DiamondSharedRelease)
        .unwrap();
    world.record_reviewed_cli(ReviewedCliAssertion::DiamondGraph).unwrap();
    world.record_reviewed_cli(ReviewedCliAssertion::DiamondStorage).unwrap();
    assert!(world.scope.complete().unwrap().is_success());
}

#[test]
#[ignore = "subprocess helper"]
fn reviewed_package_cycle_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    let mut world = reviewed_cli_world("package-cycle-rejection-001", "c11_package_registry");
    world.prepare_reviewed_cli().unwrap();
    world.execute_reviewed_package().unwrap();
    world.record_reviewed_cli(ReviewedCliAssertion::CycleError).unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::CyclePublication)
        .unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::CycleInventories)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
}

fn reviewed_cli_world(scenario_id: &str, fixture_name: &str) -> AcceptanceWorld {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::CliProcess]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = ScenarioId::parse(scenario_id).unwrap();
    metadata.capabilities = BTreeSet::from([ScenarioCapability::CompleteDescendantContainment]);
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let fixture = identify_fixture_source(
        fixture_name,
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let lease = CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(ProcessContainmentGuarantee::CompleteDescendantTree)
    });
    let decision = CapabilityExecutionDecision::for_test(
        execution_id.clone(),
        vec![CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: lease,
        }],
    );
    let plan = ScenarioPlan::new(execution_id, metadata, Some(fixture), decision).unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    world
}
