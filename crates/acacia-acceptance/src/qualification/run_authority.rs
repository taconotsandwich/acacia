use acacia_process_supervisor::{display_output, run_captured};
use std::{
    collections::BTreeMap,
    fs,
    io::Read as _,
    path::Path,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunIdentity, RunProvenance,
    RunProvenanceInput, ToolVersion,
};

use super::{INVENTORY_DOCUMENT, acceptance_catalog_digest, require_fixture_inventory};
use crate::{
    AutomatedEvidenceEnvelope, AutomatedEvidenceReport, AutomatedRunAuthority, AutomatedRunSubject,
    ExecutionTarget, FeatureCorpusSnapshot, FixtureIdentity, ReviewedFeatureCorpus,
    fixture_inventory_digest,
};

const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct AcceptanceRunAuthoritySeed {
    subject: AutomatedRunSubject,
    repository: RepositoryState,
    formal_catalog_digest: EvidenceDigest,
    closed_catalog_digest: EvidenceDigest,
    executor: String,
}

impl AcceptanceRunAuthoritySeed {
    pub fn capture(
        reviewed: &ReviewedFeatureCorpus,
        fixtures: &BTreeMap<String, FixtureIdentity>,
        target: ExecutionTarget,
    ) -> Result<Self, String> {
        require_automated_authored_target(reviewed, target)?;
        require_fixture_inventory(reviewed, fixtures).map_err(|error| error.to_string())?;
        let repository_root = reviewed.repository_root();
        let (repository, captured) =
            capture_stable_repository_state(repository_root, |revision| {
                capture_authority_bytes(reviewed, fixtures, target, revision)
            })?;
        Ok(Self {
            subject: captured.subject,
            repository,
            formal_catalog_digest: captured.formal_catalog_digest,
            closed_catalog_digest: reviewed.catalog_digest().clone(),
            executor: captured.executor,
        })
    }

    pub fn bind(&self, report: &AutomatedEvidenceReport) -> Result<AutomatedRunAuthority, String> {
        if report.target() != self.subject.target() {
            return Err(format!(
                "automated evidence target `{}` differs from captured authority target `{}`",
                report.target(),
                self.subject.target()
            ));
        }
        if report.catalog_digest() != &self.closed_catalog_digest {
            return Err(
                "automated evidence report does not bind the captured closed catalog".to_owned(),
            );
        }
        let payload_digest =
            AutomatedEvidenceEnvelope::canonical_payload_digest(report, &self.subject)?;
        let provenance = RunProvenance::new(RunProvenanceInput {
            repository: self.repository.clone(),
            catalog_digest: self.formal_catalog_digest.clone(),
            host_triple: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
            tool_versions: vec![
                ToolVersion::new("acacia-acceptance", env!("CARGO_PKG_VERSION"))
                    .map_err(|error| format!("construct acceptance tool provenance: {error}"))?,
            ],
            features: Vec::new(),
            seed: None,
            fixture_digests: vec![
                NamedDigest::new(
                    "fixture-inventory",
                    self.subject.fixture_inventory_digest().clone(),
                )
                .map_err(|error| format!("construct acceptance fixture provenance: {error}"))?,
            ],
            log_digests: vec![
                NamedDigest::new("acceptance-report", payload_digest.clone())
                    .map_err(|error| format!("construct acceptance report provenance: {error}"))?,
            ],
        })
        .map_err(|error| format!("construct acceptance run provenance: {error}"))?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("read system clock: {error}"))?
            .as_nanos();
        let run = RunIdentity::new(
            format!("acceptance-{}-{now}", std::process::id()),
            payload_digest,
            self.executor.clone(),
            self.subject.target().environment().as_str(),
            provenance,
        )
        .map_err(|error| format!("construct acceptance run identity: {error}"))?;
        Ok(AutomatedRunAuthority::new(self.subject.clone(), run))
    }

    #[must_use]
    pub fn repository_revision(&self) -> &str {
        self.subject.repository_revision()
    }
}

struct CapturedAuthorityBytes {
    subject: AutomatedRunSubject,
    formal_catalog_digest: EvidenceDigest,
    executor: String,
}

fn require_automated_authored_target(
    reviewed: &ReviewedFeatureCorpus,
    target: ExecutionTarget,
) -> Result<(), String> {
    if !target.is_automated() {
        return Err(format!(
            "acceptance run authority requires an automated target, got `{target}`"
        ));
    }
    if !reviewed
        .metadata()
        .iter()
        .any(|metadata| target.matches(metadata))
    {
        return Err(format!(
            "acceptance run authority target `{target}` is absent from the reviewed feature corpus"
        ));
    }
    Ok(())
}

fn capture_authority_bytes(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
    revision: &GitCommit,
) -> Result<CapturedAuthorityBytes, String> {
    let current_features =
        FeatureCorpusSnapshot::capture(reviewed.repository_root().join(INVENTORY_DOCUMENT))
            .map_err(|error| format!("recapture reviewed feature inventory: {error}"))?;
    if current_features.digest() != reviewed.digest() {
        return Err(
            "checked-in feature bytes differ from the reviewed feature corpus during authority \
             capture"
                .to_owned(),
        );
    }
    validate_fixture_bytes(fixtures)?;
    let fixture_digest = fixture_inventory_digest(fixtures).map_err(|error| error.to_string())?;
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve acceptance executable: {error}"))?;
    let (executable_bytes, _) = read_regular_file(&executable, "acceptance executable")?;
    let formal_catalog_digest = acceptance_catalog_digest(reviewed, revision.as_str(), target)
        .map_err(|error| format!("construct acceptance catalog digest: {error}"))?;
    Ok(CapturedAuthorityBytes {
        subject: AutomatedRunSubject::new(
            target,
            EvidenceDigest::from_bytes(&executable_bytes),
            reviewed.digest().clone(),
            fixture_digest,
            revision.as_str(),
        ),
        formal_catalog_digest,
        executor: executable.display().to_string(),
    })
}

fn validate_fixture_bytes(fixtures: &BTreeMap<String, FixtureIdentity>) -> Result<(), String> {
    for fixture in fixtures.values() {
        fixture
            .validate_current_source()
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn read_regular_file(path: &Path, description: &str) -> Result<(Vec<u8>, fs::Metadata), String> {
    let mut file = fs::File::open(path)
        .map_err(|error| format!("open {description} {}: {error}", path.display()))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("inspect {description} {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!(
            "{description} {} is not a regular file",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| format!("read {description} {}: {error}", path.display()))?;
    let final_metadata = file
        .metadata()
        .map_err(|error| format!("reinspect {description} {}: {error}", path.display()))?;
    if final_metadata.len() != bytes.len() as u64 {
        return Err(format!(
            "{description} {} changed while its authority bytes were captured",
            path.display()
        ));
    }
    Ok((bytes, final_metadata))
}

fn capture_stable_repository_state<T>(
    repository_root: &Path,
    capture: impl FnOnce(&GitCommit) -> Result<T, String>,
) -> Result<(RepositoryState, T), String> {
    capture_stable_observation(
        || read_git_head(repository_root),
        || read_git_status(repository_root),
        capture,
    )
}

pub(super) fn capture_current_repository_state(
    repository_root: &Path,
) -> Result<RepositoryState, String> {
    capture_stable_repository_state(repository_root, |_| Ok(())).map(|(state, ())| state)
}

fn capture_stable_observation<T>(
    mut read_head: impl FnMut() -> Result<GitCommit, String>,
    mut read_status: impl FnMut() -> Result<Vec<u8>, String>,
    capture: impl FnOnce(&GitCommit) -> Result<T, String>,
) -> Result<(RepositoryState, T), String> {
    let initial_head = read_head()?;
    let initial_status = read_status()?;
    let captured = capture(&initial_head)?;
    let final_status = read_status()?;
    let final_head = read_head()?;
    if initial_head != final_head {
        return Err(format!(
            "trusted Git HEAD changed during acceptance run authority capture: `{initial_head}` \
             became `{final_head}`"
        ));
    }
    if initial_status != final_status {
        return Err(
            "trusted Git worktree status changed during acceptance run authority capture"
                .to_owned(),
        );
    }
    Ok((
        RepositoryState::new(initial_head, !initial_status.is_empty()),
        captured,
    ))
}

fn read_git_head(repository_root: &Path) -> Result<GitCommit, String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repository_root)
        .args(["rev-parse", "--verify", "HEAD^{commit}"]);
    let output = run_captured(
        &mut command,
        "derive trusted Git HEAD revision",
        Some(std::time::Instant::now() + GIT_COMMAND_TIMEOUT),
        &|| false,
    )
    .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(command_failure(
            "derive trusted Git HEAD revision",
            &output.stdout,
            &output.stderr,
        ));
    }
    parse_git_head(&output.stdout)
}

fn parse_git_head(output: &[u8]) -> Result<GitCommit, String> {
    let raw = std::str::from_utf8(output)
        .map_err(|error| format!("trusted Git HEAD revision is not UTF-8: {error}"))?;
    let revision = raw
        .strip_suffix('\n')
        .ok_or_else(|| "trusted Git HEAD revision is not newline-terminated".to_owned())?;
    GitCommit::parse(revision).map_err(|error| format!("parse trusted Git HEAD revision: {error}"))
}

fn read_git_status(repository_root: &Path) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    // A refreshed index would rerun the engine-identity build script.
    command
        .arg("-C")
        .arg(repository_root)
        .args(["status", "--porcelain=v1", "--untracked-files=no"])
        .env("GIT_OPTIONAL_LOCKS", "0");
    let output = run_captured(
        &mut command,
        "derive trusted Git worktree status",
        Some(std::time::Instant::now() + GIT_COMMAND_TIMEOUT),
        &|| false,
    )
    .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(command_failure(
            "derive trusted Git worktree status",
            &output.stdout,
            &output.stderr,
        ));
    }
    Ok(output.stdout)
}

fn command_failure(context: &str, stdout: &[u8], stderr: &[u8]) -> String {
    format!(
        "{context}: stdout: {}; stderr: {}",
        display_output(stdout),
        display_output(stderr)
    )
}

#[cfg(test)]
#[path = "../tests/qualification/run_authority/mod.rs"]
mod tests;
