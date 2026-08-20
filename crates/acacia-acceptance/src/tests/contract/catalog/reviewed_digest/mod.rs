
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use super::super::{
    ScenarioCatalog, ScenarioInputAuthority, ScenarioReviewStatus, TestAuthorityScenario,
};
use crate::FeatureCorpusSnapshot;

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct Repository {
    root: PathBuf,
}

impl Repository {
    fn review(status: ScenarioReviewStatus) -> (Self, super::super::ReviewedFeatureCorpus) {
        Self::review_with_input(status, None)
    }

    fn review_with_input(
        status: ScenarioReviewStatus,
        input: Option<ScenarioInputAuthority>,
    ) -> (Self, super::super::ReviewedFeatureCorpus) {
        let root = std::env::temp_dir().join(format!(
            "acacia-reviewed-catalog-digest-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let scenario = TestAuthorityScenario::HeadlessA;
        let source_path = root.join(scenario.relative_path());
        fs::create_dir_all(source_path.parent().unwrap()).unwrap();
        fs::write(&source_path, scenario.source()).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let snapshot =
            FeatureCorpusSnapshot::capture(root.join("crates/acacia-acceptance/tests/features"))
                .unwrap();
        let mut catalog = ScenarioCatalog::from_test_authority(&[(scenario, status)]).unwrap();
        if let Some(input) = input {
            catalog.entries[0].input_authority = input;
        }
        let reviewed = catalog.review_for_tests(&root, snapshot).unwrap();
        (Self { root }, reviewed)
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn reviewed_catalog_digest_is_checkout_location_independent() {
    let (_first_repository, first) = Repository::review(ScenarioReviewStatus::Approved);
    let (_second_repository, second) = Repository::review(ScenarioReviewStatus::Approved);

    assert_eq!(first.catalog_digest(), second.catalog_digest());
}

#[test]
fn reviewed_catalog_digest_binds_review_disposition() {
    let (_approved_repository, approved) = Repository::review(ScenarioReviewStatus::Approved);
    let (_disputed_repository, disputed) = Repository::review(ScenarioReviewStatus::Disputed);

    assert_ne!(approved.catalog_digest(), disputed.catalog_digest());

    let (_constructed_repository, constructed) = Repository::review_with_input(
        ScenarioReviewStatus::Approved,
        Some(ScenarioInputAuthority::Constructed),
    );
    assert_ne!(approved.catalog_digest(), constructed.catalog_digest());
}
