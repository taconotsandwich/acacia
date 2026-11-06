use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::{ExecutionPartition, ExecutionTarget};
use crate::{
    FeatureCorpusSnapshot,
    contract::{
        AcceptanceEnvironment, AutomationMode, ReviewedFeatureCorpus, ScenarioCatalog,
        ScenarioReviewStatus, TestAuthorityScenario,
    },
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TempRepository {
    root: PathBuf,
}

impl TempRepository {
    fn review(
        scenarios: &[(TestAuthorityScenario, ScenarioReviewStatus)],
    ) -> (Self, ReviewedFeatureCorpus) {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acacia-execution-partition-{}-{sequence}",
            std::process::id()
        ));
        let inventory = root.join("crates/acacia-acceptance/tests/features");
        fs::create_dir_all(&inventory).unwrap();
        for (scenario, _) in scenarios {
            fs::write(root.join(scenario.relative_path()), scenario.source()).unwrap();
        }
        let root = fs::canonicalize(root).unwrap();
        let snapshot = FeatureCorpusSnapshot::capture(&inventory).unwrap();
        let catalog = ScenarioCatalog::from_test_authority(scenarios).unwrap();
        let reviewed = catalog.review_for_tests(&root, snapshot).unwrap();
        (Self { root }, reviewed)
    }
}

impl Drop for TempRepository {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn reviewed_partition_contains_only_approved_execution_identities() {
    let (_repository, reviewed) = TempRepository::review(&[
        (
            TestAuthorityScenario::HeadlessA,
            ScenarioReviewStatus::Approved,
        ),
        (
            TestAuthorityScenario::HeadlessB,
            ScenarioReviewStatus::Disputed,
        ),
    ]);
    let target = ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless);

    let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap();
    let approved = reviewed
        .metadata()
        .iter()
        .find(|scenario| scenario.scenario_id.as_str() == TestAuthorityScenario::HeadlessA.id())
        .unwrap();
    let disputed = reviewed
        .metadata()
        .iter()
        .find(|scenario| scenario.scenario_id.as_str() == TestAuthorityScenario::HeadlessB.id())
        .unwrap();

    assert_eq!(
        partition.scenario_ids(),
        &BTreeSet::from([approved.scenario_id.to_string()])
    );
    assert_eq!(
        partition.execution_ids(),
        &approved.execution_ids().into_iter().collect()
    );
    for execution_id in disputed.execution_ids() {
        assert!(!partition.execution_ids().contains(&execution_id));
    }
}

#[test]
fn all_disputed_reviewed_target_is_an_exact_empty_partition() {
    let (_repository, reviewed) = TempRepository::review(&[
        (
            TestAuthorityScenario::HeadlessA,
            ScenarioReviewStatus::Disputed,
        ),
        (
            TestAuthorityScenario::HeadlessB,
            ScenarioReviewStatus::Disputed,
        ),
    ]);
    let target = ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless);

    let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap();

    assert_eq!(partition.target(), target);
    assert!(partition.scenario_ids().is_empty());
    assert!(partition.execution_ids().is_empty());
}

#[test]
fn metadata_partition_still_rejects_an_unmatched_target() {
    let (_repository, reviewed) = TempRepository::review(&[(
        TestAuthorityScenario::HeadlessA,
        ScenarioReviewStatus::Approved,
    )]);
    let target = ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu);

    let error = ExecutionPartition::from_metadata(reviewed.metadata(), target).unwrap_err();

    assert_eq!(
        error,
        "automated/gpu execution partition contains no approved scenarios"
    );
}
