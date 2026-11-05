use std::{collections::BTreeMap, path::Path};

#[cfg(unix)]
use std::{
    fs::OpenOptions,
    io::Read as _,
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
};

use acacia_validation::RepositoryState;

use crate::{
    AutomatedEvidenceEnvelope, FeatureCorpusSnapshot, FixtureIdentity, ReviewedFeatureCorpus,
    resolve_scenario_fixtures, review_feature_corpus,
};

use super::{
    AcceptanceEvidenceSubmission, AcceptanceQualification, AcceptanceQualificationError,
    CompleteAcceptanceCatalogQualification, INVENTORY_DOCUMENT, invalid_input,
    qualify_acceptance_report, qualify_complete_acceptance_catalog, require_nonempty,
    run_authority,
};

const LOCAL_FIXTURES_DOCUMENT: &str = "crates/acacia-acceptance/tests/fixtures";
const SHARED_FIXTURES_DOCUMENT: &str = "samples";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedAcceptanceCatalogArtifact {
    evidence_locator: String,
    bytes: Vec<u8>,
}

impl PublishedAcceptanceCatalogArtifact {
    #[must_use]
    pub fn new(evidence_locator: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            evidence_locator: evidence_locator.into(),
            bytes,
        }
    }

    #[must_use]
    pub fn evidence_locator(&self) -> &str {
        &self.evidence_locator
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

struct PublishedQualificationContext {
    repository: RepositoryState,
    reviewed: ReviewedFeatureCorpus,
    fixtures: BTreeMap<String, FixtureIdentity>,
}

pub fn qualify_published_acceptance_report(
    repository_root: &Path,
    envelope: &AutomatedEvidenceEnvelope,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let context = capture_context(repository_root)?;
    validate_envelope_context(envelope, &context.repository)?;
    let authority = envelope.published_authority().map_err(invalid_input)?;
    let qualification = qualify_acceptance_report(
        &context.reviewed,
        &context.fixtures,
        envelope,
        &authority,
        context.repository.commit().as_str(),
        evidence_locator,
    )?;
    revalidate_context(repository_root, &context)?;
    Ok(qualification)
}

pub fn qualify_published_acceptance_catalog(
    repository_root: &Path,
    artifacts: Vec<PublishedAcceptanceCatalogArtifact>,
) -> Result<CompleteAcceptanceCatalogQualification, AcceptanceQualificationError> {
    let context = capture_context(repository_root)?;
    let mut submissions = Vec::with_capacity(artifacts.len());
    for artifact in artifacts {
        require_nonempty(&artifact.evidence_locator, "evidence locator")?;
        let envelope = AutomatedEvidenceEnvelope::parse(&artifact.bytes).map_err(|error| {
            invalid_input(format!(
                "canonical acceptance artifact `{}` is invalid: {error}",
                artifact.evidence_locator
            ))
        })?;
        validate_envelope_context(&envelope, &context.repository)?;
        let authority = envelope.published_authority().map_err(invalid_input)?;
        submissions.push(AcceptanceEvidenceSubmission {
            envelope,
            authority,
            evidence_locator: artifact.evidence_locator,
        });
    }
    let qualification = qualify_complete_acceptance_catalog(
        &context.reviewed,
        &context.fixtures,
        submissions,
        context.repository.commit().as_str(),
    )?;
    revalidate_context(repository_root, &context)?;
    Ok(qualification)
}

fn capture_context(
    repository_root: &Path,
) -> Result<PublishedQualificationContext, AcceptanceQualificationError> {
    let repository =
        run_authority::capture_current_repository_state(repository_root).map_err(invalid_input)?;
    let snapshot = FeatureCorpusSnapshot::capture(repository_root.join(INVENTORY_DOCUMENT))
        .map_err(|error| invalid_input(format!("capture live acceptance features: {error}")))?;
    let reviewed = review_feature_corpus(repository_root, snapshot)
        .map_err(|error| invalid_input(format!("review live acceptance features: {error}")))?;
    let fixtures = resolve_scenario_fixtures(
        &reviewed,
        &repository_root.join(LOCAL_FIXTURES_DOCUMENT),
        &repository_root.join(SHARED_FIXTURES_DOCUMENT),
    )
    .map_err(|error| invalid_input(format!("resolve live acceptance fixtures: {error}")))?;
    Ok(PublishedQualificationContext {
        repository,
        reviewed,
        fixtures,
    })
}

fn validate_envelope_context(
    envelope: &AutomatedEvidenceEnvelope,
    repository: &RepositoryState,
) -> Result<(), AcceptanceQualificationError> {
    if envelope.provenance().repository() != repository {
        return Err(invalid_input(
            "published acceptance evidence repository state differs from the live worktree"
                .to_owned(),
        ));
    }
    validate_published_executable(envelope)
}

fn revalidate_context(
    repository_root: &Path,
    initial: &PublishedQualificationContext,
) -> Result<(), AcceptanceQualificationError> {
    let final_snapshot = FeatureCorpusSnapshot::capture(repository_root.join(INVENTORY_DOCUMENT))
        .map_err(|error| {
        invalid_input(format!("recapture live acceptance features: {error}"))
    })?;
    if final_snapshot.digest() != initial.reviewed.digest() {
        return Err(invalid_input(
            "acceptance feature bytes changed during published evidence qualification".to_owned(),
        ));
    }
    let final_fixtures = resolve_scenario_fixtures(
        &initial.reviewed,
        &repository_root.join(LOCAL_FIXTURES_DOCUMENT),
        &repository_root.join(SHARED_FIXTURES_DOCUMENT),
    )
    .map_err(|error| invalid_input(format!("revalidate live acceptance fixtures: {error}")))?;
    if final_fixtures != initial.fixtures {
        return Err(invalid_input(
            "acceptance fixture bytes changed during published evidence qualification".to_owned(),
        ));
    }
    let final_repository =
        run_authority::capture_current_repository_state(repository_root).map_err(invalid_input)?;
    if final_repository != initial.repository {
        return Err(invalid_input(
            "Git worktree state changed during published acceptance evidence qualification"
                .to_owned(),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn validate_published_executable(
    envelope: &AutomatedEvidenceEnvelope,
) -> Result<(), AcceptanceQualificationError> {
    let run = envelope.run();
    let path = Path::new(run.executor());
    if !path.is_absolute() {
        return Err(invalid_input(
            "published acceptance executor path is not absolute".to_owned(),
        ));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            invalid_input(format!(
                "open published acceptance executor {}: {error}",
                path.display()
            ))
        })?;
    let metadata = file.metadata().map_err(|error| {
        invalid_input(format!(
            "inspect published acceptance executor {}: {error}",
            path.display()
        ))
    })?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err(invalid_input(format!(
            "published acceptance executor {} is not an executable regular file",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|error| {
        invalid_input(format!(
            "read published acceptance executor {}: {error}",
            path.display()
        ))
    })?;
    let final_metadata = file.metadata().map_err(|error| {
        invalid_input(format!(
            "reinspect published acceptance executor {}: {error}",
            path.display()
        ))
    })?;
    if metadata.len() != final_metadata.len() || final_metadata.len() != bytes.len() as u64 {
        return Err(invalid_input(format!(
            "published acceptance executor {} changed while it was read",
            path.display()
        )));
    }
    if &acacia_validation::EvidenceDigest::from_bytes(&bytes) != envelope.executable_digest() {
        return Err(invalid_input(
            "published acceptance executor bytes differ from the run subject".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_published_executable(
    _envelope: &AutomatedEvidenceEnvelope,
) -> Result<(), AcceptanceQualificationError> {
    Err(invalid_input(
        "published acceptance evidence qualification is supported only on Unix hosts".to_owned(),
    ))
}
