use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use acacia_acceptance::{
    acceptance_catalog_digest, fixture_inventory_digest, AutomatedRunSubject, EvidenceReport,
    ExecutionTarget, FixtureIdentity, ReviewedFeatureCorpus,
};
use acacia_validation::{
    EvidenceDigest, GitCommit, NamedDigest, RepositoryState, RunIdentity, RunProvenance,
    RunProvenanceInput, ToolVersion,
};

pub(crate) fn qualification_run(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    repository_root: &Path,
    target: ExecutionTarget,
    report: &EvidenceReport,
) -> Result<(RunIdentity, AutomatedRunSubject), String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve acceptance executable: {error}"))?;
    let executable_bytes = fs::read(&executable).map_err(|error| {
        format!(
            "read acceptance executable {}: {error}",
            executable.display()
        )
    })?;
    let executable_digest = EvidenceDigest::from_bytes(&executable_bytes);
    let feature_digest = reviewed.digest().clone();
    for fixture in fixtures.values() {
        for file in &fixture.files {
            let path = fixture.source_path.join(&file.relative_path);
            let bytes = fs::read(&path).map_err(|error| {
                format!("read fixture identity file {}: {error}", path.display())
            })?;
            let metadata = fs::metadata(&path).map_err(|error| {
                format!("inspect fixture identity file {}: {error}", path.display())
            })?;
            let observed_digest = EvidenceDigest::from_bytes(&bytes);
            if observed_digest != file.content_digest
                || bytes.len() as u64 != file.byte_length
                || bytes != file.contents
                || permission_mode(&metadata) != file.permission_mode
            {
                return Err(format!(
                    "fixture identity file {} changed before run identity was constructed",
                    path.display()
                ));
            }
        }
    }
    let fixture_digest = fixture_inventory_digest(fixtures).map_err(|error| error.to_string())?;
    let (repository_revision, repository_state) =
        trusted_repository_identity(repository_root, &feature_digest, &fixture_digest)?;
    let catalog_digest = acceptance_catalog_digest(reviewed, &repository_revision, target)
        .map_err(|error| format!("construct acceptance catalog digest: {error}"))?;
    let report_digest = EvidenceDigest::from_bytes(report.encode().as_bytes());
    let subject = AutomatedRunSubject::new(
        target,
        executable_digest,
        feature_digest,
        fixture_digest.clone(),
        repository_revision,
    );
    let provenance = RunProvenance::new(RunProvenanceInput {
        repository: repository_state,
        catalog_digest,
        host_triple: format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
        tool_versions: vec![
            ToolVersion::new("acacia-acceptance", env!("CARGO_PKG_VERSION"))
                .map_err(|error| format!("construct acceptance tool provenance: {error}"))?,
        ],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![NamedDigest::new("fixture-inventory", fixture_digest)
            .map_err(|error| format!("construct acceptance fixture provenance: {error}"))?],
        log_digests: vec![NamedDigest::new("acceptance-report", report_digest)
            .map_err(|error| format!("construct acceptance report provenance: {error}"))?],
    })
    .map_err(|error| format!("construct acceptance run provenance: {error}"))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("read system clock: {error}"))?
        .as_nanos();
    let run = RunIdentity::new(
        format!("acceptance-{}-{now}", std::process::id()),
        subject.digest(),
        executable.display().to_string(),
        target.environment().as_str(),
        provenance,
    )
    .map_err(|error| format!("construct acceptance run identity: {error}"))?;
    Ok((run, subject))
}

fn trusted_repository_identity(
    repository_root: &Path,
    feature_digest: &EvidenceDigest,
    fixture_digest: &EvidenceDigest,
) -> Result<(String, RepositoryState), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repository_root)
        .args(["rev-parse", "--verify", "HEAD^{commit}"])
        .output()
        .map_err(|error| format!("derive trusted Git HEAD revision: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "derive trusted Git HEAD revision: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let raw = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("trusted Git HEAD revision is not UTF-8: {error}"))?;
    let commit = raw
        .strip_suffix('\n')
        .ok_or_else(|| "trusted Git HEAD revision is not newline-terminated".to_owned())?;
    if !matches!(commit.len(), 40 | 64)
        || !commit
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(format!(
            "trusted Git HEAD revision `{commit}` is not a canonical object ID"
        ));
    }
    let commit = GitCommit::parse(commit)
        .map_err(|error| format!("parse trusted Git HEAD revision: {error}"))?;
    let status = Command::new("git")
        .arg("-C")
        .arg(repository_root)
        .args(["status", "--porcelain=v1", "--untracked-files=all"])
        .output()
        .map_err(|error| format!("derive trusted Git worktree status: {error}"))?;
    if !status.status.success() {
        return Err(format!(
            "derive trusted Git worktree status: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    let revision = format!(
        "git-head:{commit};feature-corpus:{feature_digest};fixture-inventory:{fixture_digest}"
    );
    Ok((
        revision,
        RepositoryState::new(commit, !status.stdout.is_empty()),
    ))
}

#[cfg(unix)]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    u32::from(metadata.permissions().readonly())
}
