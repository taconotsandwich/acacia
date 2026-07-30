use std::path::Path;

use acacia_validation::EvidenceDigest;

use super::{FeatureCorpusSnapshot, ScenarioCatalog, ScenarioInputAuthority, ScenarioMetadata};

pub(super) fn reviewed_catalog_digest(
    repository_root: &Path,
    snapshot: &FeatureCorpusSnapshot,
    metadata: &[ScenarioMetadata],
    catalog: &ScenarioCatalog,
) -> Result<EvidenceDigest, String> {
    let mut authority_digests = Vec::new();
    for scenario in metadata {
        let entry = catalog
            .entries
            .iter()
            .find(|entry| entry.scenario_id() == &scenario.scenario_id)
            .ok_or_else(|| {
                format!(
                    "scenario `{}` is absent from the reviewed catalog digest",
                    scenario.scenario_id
                )
            })?;
        let source = snapshot.source(&scenario.source_path).ok_or_else(|| {
            format!(
                "scenario `{}` source is absent from the reviewed catalog digest",
                scenario.scenario_id
            )
        })?;
        let source_path = source
            .source_path
            .strip_prefix(repository_root)
            .map_err(|_| {
                format!(
                    "scenario `{}` source is outside the reviewed catalog repository",
                    scenario.scenario_id
                )
            })?;
        for execution_id in scenario.execution_ids() {
            let authority = entry.evidence_authority(
                execution_id,
                scenario,
                source_path,
                &source.content_digest,
                snapshot.digest(),
            )?;
            authority_digests.push(authority.digest().clone());
        }
    }
    authority_digests.sort();
    let mut encoded = Vec::new();
    push_field(&mut encoded, b"acacia-reviewed-scenario-catalog");
    for digest in &authority_digests {
        push_field(&mut encoded, digest.as_str().as_bytes());
    }
    push_field(
        &mut encoded,
        &(authority_digests.len() as u64).to_be_bytes(),
    );
    let mut input_authorities = catalog.entries.iter().collect::<Vec<_>>();
    input_authorities.sort_by_key(|entry| entry.scenario_id());
    for entry in &input_authorities {
        push_field(&mut encoded, entry.scenario_id().as_str().as_bytes());
        match entry.input_authority() {
            ScenarioInputAuthority::Constructed => {
                push_field(&mut encoded, b"constructed");
                push_field(&mut encoded, b"");
                push_field(&mut encoded, b"");
                push_field(&mut encoded, b"");
            }
            ScenarioInputAuthority::Fixture {
                source_kind,
                name,
                layout,
            } => {
                push_field(&mut encoded, b"fixture");
                push_field(&mut encoded, source_kind.as_str().as_bytes());
                push_field(&mut encoded, name.as_bytes());
                push_field(&mut encoded, layout.as_str().as_bytes());
            }
        }
    }
    push_field(
        &mut encoded,
        &(input_authorities.len() as u64).to_be_bytes(),
    );
    Ok(EvidenceDigest::from_bytes(&encoded))
}

fn push_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}

#[cfg(test)]
mod tests {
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
            let snapshot = FeatureCorpusSnapshot::capture(
                root.join("crates/acacia-acceptance/tests/features"),
            )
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
}
