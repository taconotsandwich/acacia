use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;
use crate::{
    CapabilityPreflightOutcome, CapabilityProbeLease, ProcessContainmentGuarantee,
    contract::runner_capability,
};

#[test]
fn post_reap_containment_drift_is_a_teardown_failure() {
    // Declare no runtime play: together with containment it selects the
    // native worker fixture, which this teardown check never uses.
    let mut metadata = metadata_with(BTreeSet::new(), ClockControl::None, RandomnessControl::None);
    metadata
        .capabilities
        .insert(ScenarioCapability::CompleteDescendantContainment);
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let observed = Rc::new(Cell::new(Some(
        ProcessContainmentGuarantee::ProcessGroupOnly,
    )));
    let lease_observation = Rc::clone(&observed);
    let lease =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", move || {
            lease_observation.get()
        });
    let decision = CapabilityExecutionDecision::for_test(
        execution_id.clone(),
        vec![CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: lease,
        }],
    );
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let sink_records = Rc::clone(&recorded);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, report| {
        sink_records.borrow_mut().push((draft, report));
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
    let mut scope = ScenarioScope::default();
    scope.install(plan).unwrap();
    install_planned_workspace(&mut scope);
    observed.set(Some(ProcessContainmentGuarantee::CompleteDescendantTree));

    let report = scope.complete().unwrap();

    assert!(!report.is_success());
    let failure = report
        .failures()
        .find(|failure| {
            failure.phase == ScenarioTeardownPhase::ReapProcesses
                && failure.resource == "capability:complete-descendant-containment"
        })
        .expect("post-reap containment drift must be a teardown failure");
    assert!(failure.message.contains("guarantee drifted"), "{failure:?}");
    assert_eq!(recorded.borrow().len(), 1);
    assert!(!recorded.borrow()[0].1.is_success());
}
