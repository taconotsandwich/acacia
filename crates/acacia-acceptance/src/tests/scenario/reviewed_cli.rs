use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use super::{
    contained::{require_contained_helper_passes, require_helper_marker},
    *,
};
use crate::{
    AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeLease, ProcessContainmentGuarantee,
    ReviewedCliAssertion, contract::runner_capability,
};

type Drafts = Rc<RefCell<Vec<ScenarioCompletionDraft>>>;

const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_REVIEWED_CLI_HELPER";
const INVALID_BUILD_HELPER_TEST: &str =
    "scenario::tests::reviewed_cli::reviewed_invalid_build_subprocess_helper";
const DIAMOND_HELPER_TEST: &str =
    "scenario::tests::reviewed_cli::reviewed_package_diamond_subprocess_helper";
const CYCLE_HELPER_TEST: &str =
    "scenario::tests::reviewed_cli::reviewed_package_cycle_subprocess_helper";

#[test]
fn reviewed_invalid_build_driver_executes_both_outline_rows() {
    require_contained_helper_passes(
        INVALID_BUILD_HELPER_TEST,
        HELPER_ENV,
        "reviewed invalid build driver",
    );
}

#[test]
fn reviewed_package_driver_records_diamond_product_observations() {
    require_contained_helper_passes(
        DIAMOND_HELPER_TEST,
        HELPER_ENV,
        "reviewed package diamond driver",
    );
}

#[test]
fn reviewed_package_driver_records_cycle_product_observations() {
    require_contained_helper_passes(
        CYCLE_HELPER_TEST,
        HELPER_ENV,
        "reviewed package cycle driver",
    );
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
        let (mut world, drafts) =
            reviewed_cli_world("build-invalid-request-001", "c11_platform_build");
        world.prepare_reviewed_cli().unwrap();
        world
            .execute_reviewed_invalid_build(target, profile)
            .unwrap();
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
        let observations = observations(&drafts);
        assert_eq!(observations.len(), 7);
        assert_eq!(
            observations.get("build.error"),
            Some(&ObservationValue::Text(
                "the exact typed rejection selected by the reviewed example row".to_owned()
            ))
        );
        assert_eq!(
            observations.get("project.inventory"),
            Some(&ObservationValue::Text(
                "byte-for-byte identical to the captured pre-build inventory".to_owned()
            ))
        );
        assert_eq!(
            observations.get("output.inventory"),
            Some(&ObservationValue::Text(
                "byte-for-byte identical to the captured empty output inventory".to_owned()
            ))
        );
        for id in [
            "published-artifact.count",
            "published-manifest.count",
            "published-lockfile.count",
            "partial-staging-tree.count",
        ] {
            assert_eq!(observations.get(id), Some(&ObservationValue::U64(0)));
        }
    }
}

#[test]
#[ignore = "subprocess helper"]
fn reviewed_package_diamond_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    let (mut world, drafts) =
        reviewed_cli_world("package-diamond-resolution-001", "c11_package_registry");
    world.prepare_reviewed_cli().unwrap();
    world.execute_reviewed_package().unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::DiamondSharedRelease)
        .unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::DiamondGraph)
        .unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::DiamondStorage)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
    let observations = observations(&drafts);
    assert_eq!(observations.len(), 5);
    assert_eq!(
        observations.get("shared-release.count"),
        Some(&ObservationValue::U64(1))
    );
    assert_eq!(
        observations.get("graph.projection"),
        Some(&ObservationValue::Text(
            "the exact reviewed highest-compatible c11-shared graph".to_owned()
        ))
    );
    assert_eq!(
        observations.get("lockfile.projection"),
        Some(&ObservationValue::Text(
            "the canonical lockfile with exact reviewed source identities, versions, tags, \
             commits, and dependency edges"
                .to_owned()
        ))
    );
}

#[test]
#[ignore = "subprocess helper"]
fn reviewed_package_cycle_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    let (mut world, drafts) =
        reviewed_cli_world("package-cycle-rejection-001", "c11_package_registry");
    world.prepare_reviewed_cli().unwrap();
    world.execute_reviewed_package().unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::CycleError)
        .unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::CyclePublication)
        .unwrap();
    world
        .record_reviewed_cli(ReviewedCliAssertion::CycleInventories)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
    let observations = observations(&drafts);
    assert_eq!(observations.len(), 7);
    assert_eq!(
        observations.get("package.error"),
        Some(&ObservationValue::Text(
            "typed circular-dependency c11-cycle-a, c11-cycle-b, c11-cycle-a".to_owned()
        ))
    );
    assert_eq!(
        observations.get("published-lockfile.count"),
        Some(&ObservationValue::U64(0))
    );
    assert_eq!(
        observations.get("published-cache.count"),
        Some(&ObservationValue::U64(0))
    );
    assert_eq!(
        observations.get("published-checkout.count"),
        Some(&ObservationValue::U64(0))
    );
    assert_eq!(
        observations.get("published-build-artifact.count"),
        Some(&ObservationValue::U64(0))
    );
}

fn reviewed_cli_world(scenario_id: &str, fixture_name: &str) -> (AcceptanceWorld, Drafts) {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::CliProcess]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.capabilities = BTreeSet::from([ScenarioCapability::CompleteDescendantContainment]);
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());
    let fixture = identify_fixture_source(
        fixture_name,
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let lease =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        });
    let decision = CapabilityExecutionDecision::for_test(
        execution_id.clone(),
        vec![CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: lease,
        }],
    );
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let sink_drafts = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        sink_drafts.borrow_mut().push(draft);
        Ok(())
    });
    let plan = ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        Some(fixture),
        decision,
        sink,
    )
    .unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    (world, drafts)
}

fn observations(drafts: &Drafts) -> BTreeMap<String, ObservationValue> {
    let drafts = drafts.borrow();
    assert_eq!(drafts.len(), 1);
    drafts[0]
        .observations
        .iter()
        .map(|observation| {
            (
                observation.id().as_str().to_owned(),
                observation.value().clone(),
            )
        })
        .collect()
}
