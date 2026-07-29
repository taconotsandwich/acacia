use std::path::Path;

#[cfg(unix)]
use std::{
    fs::OpenOptions,
    io::Read as _,
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
};

use crate::{
    resolve_scenario_fixtures, review_feature_corpus, AutomatedEvidenceEnvelope,
    FeatureCorpusSnapshot,
};

use super::{
    invalid_input, qualify_acceptance_report, run_authority, AcceptanceQualification,
    AcceptanceQualificationError, INVENTORY_DOCUMENT,
};

const LOCAL_FIXTURES_DOCUMENT: &str = "crates/acacia-acceptance/tests/fixtures";
const SHARED_FIXTURES_DOCUMENT: &str = "samples";

pub fn qualify_published_acceptance_report(
    repository_root: &Path,
    envelope: &AutomatedEvidenceEnvelope,
    evidence_locator: &str,
) -> Result<AcceptanceQualification, AcceptanceQualificationError> {
    let initial_repository =
        run_authority::capture_current_repository_state(repository_root).map_err(invalid_input)?;
    if envelope.provenance().repository() != &initial_repository {
        return Err(invalid_input(
            "published acceptance evidence repository state differs from the live worktree"
                .to_owned(),
        ));
    }
    validate_published_executable(envelope)?;

    let snapshot = FeatureCorpusSnapshot::capture(repository_root.join(INVENTORY_DOCUMENT))
        .map_err(|error| invalid_input(format!("capture live acceptance features: {error}")))?;
    let reviewed = review_feature_corpus(repository_root, snapshot)
        .map_err(|error| invalid_input(format!("review live acceptance features: {error}")))?;
    let fixtures = resolve_scenario_fixtures(
        reviewed.features(),
        &repository_root.join(LOCAL_FIXTURES_DOCUMENT),
        &repository_root.join(SHARED_FIXTURES_DOCUMENT),
    )
    .map_err(|error| invalid_input(format!("resolve live acceptance fixtures: {error}")))?;
    let authority = envelope.published_authority().map_err(invalid_input)?;
    let qualification = qualify_acceptance_report(
        &reviewed,
        &fixtures,
        envelope,
        &authority,
        initial_repository.commit().as_str(),
        evidence_locator,
    )?;

    let final_snapshot = FeatureCorpusSnapshot::capture(repository_root.join(INVENTORY_DOCUMENT))
        .map_err(|error| {
        invalid_input(format!("recapture live acceptance features: {error}"))
    })?;
    if final_snapshot.digest() != reviewed.digest() {
        return Err(invalid_input(
            "acceptance feature bytes changed during published evidence qualification".to_owned(),
        ));
    }
    let final_fixtures = resolve_scenario_fixtures(
        reviewed.features(),
        &repository_root.join(LOCAL_FIXTURES_DOCUMENT),
        &repository_root.join(SHARED_FIXTURES_DOCUMENT),
    )
    .map_err(|error| invalid_input(format!("revalidate live acceptance fixtures: {error}")))?;
    if final_fixtures != fixtures {
        return Err(invalid_input(
            "acceptance fixture bytes changed during published evidence qualification".to_owned(),
        ));
    }
    let final_repository =
        run_authority::capture_current_repository_state(repository_root).map_err(invalid_input)?;
    if final_repository != initial_repository {
        return Err(invalid_input(
            "Git worktree state changed during published acceptance evidence qualification"
                .to_owned(),
        ));
    }
    Ok(qualification)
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
