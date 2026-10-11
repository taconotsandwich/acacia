#[path = "specification/markdown.rs"]
mod markdown;
#[path = "specification/triage.rs"]
mod triage;

use std::{
    ffi::OsStr,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use sha2::{Digest, Sha256};

use markdown::parse_candidates;

pub use triage::{
    CandidatePresence, CandidateVersion, DecisionRecord, SpecificationCandidateRecord,
    SpecificationReconciliation, SpecificationTriageDecision, SpecificationTriageError,
    SpecificationTriageLedger, SpecificationTriageState,
};

const CANDIDATE_ID_PREFIX: &str = "spec-candidate:";
const DIGEST_PREFIX: &str = "sha256:";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpecificationCandidateId(String);

impl SpecificationCandidateId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SpecificationCandidateId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecificationCandidateLocation {
    pub document: PathBuf,
    pub heading_path: Vec<String>,
    pub line_start: usize,
    pub line_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecificationCandidate {
    pub id: SpecificationCandidateId,
    pub claim: String,
    pub normalized_claim: String,
    pub content_digest: String,
    pub locations: Vec<SpecificationCandidateLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecificationSnapshotSource {
    GitRevision {
        repository: PathBuf,
        requested_revision: String,
        commit: String,
    },
    Worktree {
        repository: PathBuf,
        selected_path: PathBuf,
        head_commit: String,
        dirty: bool,
        dirty_paths: Vec<PathBuf>,
    },
}

impl SpecificationSnapshotSource {
    pub fn is_dirty(&self) -> bool {
        matches!(self, Self::Worktree { dirty: true, .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecificationSnapshot {
    pub source: SpecificationSnapshotSource,
    pub candidates: Vec<SpecificationCandidate>,
    pub digest: String,
}

pub struct SpecificationScanner;

impl SpecificationScanner {
    pub fn scan_revision(
        repository: impl AsRef<Path>,
        revision: &str,
    ) -> Result<SpecificationSnapshot, SpecificationScanError> {
        if revision.trim().is_empty() {
            return Err(SpecificationScanError::EmptyRevision);
        }
        let selected = canonical_path(repository.as_ref())?;
        if !selected.is_dir() {
            return Err(SpecificationScanError::NotDirectory(selected));
        }
        let repository = repository_root(&selected)?;
        let commit = resolve_commit(&repository, revision)?;
        let paths = revision_markdown_paths(&repository, &commit)?;
        let mut candidates = Vec::new();
        for document in paths {
            let object = format!("{commit}:{}", path_text(&document));
            let bytes = git(
                &repository,
                "read specification revision document",
                &["cat-file", "blob", &object],
            )?;
            let source = String::from_utf8(bytes)
                .map_err(|_| SpecificationScanError::NonUtf8Document(document.clone()))?;
            candidates.extend(candidates_from_document(&document, &source));
        }
        let source = SpecificationSnapshotSource::GitRevision {
            repository,
            requested_revision: revision.to_owned(),
            commit,
        };
        Ok(snapshot(source, candidates))
    }

    pub fn scan_worktree(
        selected_path: impl AsRef<Path>,
    ) -> Result<SpecificationSnapshot, SpecificationScanError> {
        let selected_path = canonical_path(selected_path.as_ref())?;
        let repository_probe = if selected_path.is_dir() {
            selected_path.as_path()
        } else {
            selected_path.parent().ok_or_else(|| {
                SpecificationScanError::PathOutsideRepository(selected_path.clone())
            })?
        };
        let repository = repository_root(repository_probe)?;
        let relative_selection = selected_path
            .strip_prefix(&repository)
            .map_err(|_| SpecificationScanError::PathOutsideRepository(selected_path.clone()))?;
        let head_commit = resolve_commit(&repository, "HEAD")?;
        let dirty_paths = worktree_dirty_paths(&repository, relative_selection)?;
        let mut files = Vec::new();
        collect_worktree_markdown(&selected_path, &mut files)?;
        files.sort();

        let mut candidates = Vec::new();
        for file in files {
            let document = file
                .strip_prefix(&repository)
                .map_err(|_| SpecificationScanError::PathOutsideRepository(file.clone()))?
                .to_path_buf();
            let source = fs::read_to_string(&file).map_err(|error| SpecificationScanError::Io {
                path: file.clone(),
                message: error.to_string(),
            })?;
            candidates.extend(candidates_from_document(&document, &source));
        }
        let source = SpecificationSnapshotSource::Worktree {
            repository,
            selected_path,
            head_commit,
            dirty: !dirty_paths.is_empty(),
            dirty_paths,
        };
        Ok(snapshot(source, candidates))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecificationScanError {
    EmptyRevision,
    NotDirectory(PathBuf),
    PathOutsideRepository(PathBuf),
    NonUtf8GitOutput(&'static str),
    NonUtf8Document(PathBuf),
    Io {
        path: PathBuf,
        message: String,
    },
    Git {
        operation: &'static str,
        message: String,
    },
    MalformedGitStatus,
}

impl std::fmt::Display for SpecificationScanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyRevision => formatter.write_str("specification revision must not be empty"),
            Self::NotDirectory(path) => {
                write!(
                    formatter,
                    "specification repository is not a directory: {}",
                    path.display()
                )
            }
            Self::PathOutsideRepository(path) => write!(
                formatter,
                "selected specification path is outside its Git repository: {}",
                path.display()
            ),
            Self::NonUtf8GitOutput(operation) => {
                write!(
                    formatter,
                    "Git returned non-UTF-8 output while trying to {operation}"
                )
            }
            Self::NonUtf8Document(path) => {
                write!(
                    formatter,
                    "specification document is not UTF-8: {}",
                    path.display()
                )
            }
            Self::Io { path, message } => {
                write!(formatter, "could not read {}: {message}", path.display())
            }
            Self::Git { operation, message } => {
                write!(formatter, "could not {operation}: {message}")
            }
            Self::MalformedGitStatus => {
                formatter.write_str("Git returned malformed porcelain status output")
            }
        }
    }
}

impl std::error::Error for SpecificationScanError {}

fn candidates_from_document(document: &Path, source: &str) -> Vec<SpecificationCandidate> {
    parse_candidates(document, source)
        .into_iter()
        .map(|candidate| {
            let id = SpecificationCandidateId(format!(
                "{CANDIDATE_ID_PREFIX}{}",
                digest_hex(
                    "design-candidate-anchor-v1",
                    [candidate.anchor.as_bytes()]
                )
            ));
            let content_digest = format!(
                "{DIGEST_PREFIX}{}",
                digest_hex(
                    "design-candidate-content-v1",
                    [candidate.normalized_claim.as_bytes()]
                )
            );
            SpecificationCandidate {
                id,
                claim: candidate.claim,
                normalized_claim: candidate.normalized_claim,
                content_digest,
                locations: vec![SpecificationCandidateLocation {
                    document: document.to_path_buf(),
                    heading_path: candidate.heading_path,
                    line_start: candidate.line_start,
                    line_end: candidate.line_end,
                }],
            }
        })
        .collect()
}

fn snapshot(
    source: SpecificationSnapshotSource,
    candidates: Vec<SpecificationCandidate>,
) -> SpecificationSnapshot {
    let mut fields = Vec::<Vec<u8>>::new();
    match &source {
        SpecificationSnapshotSource::GitRevision { commit, .. } => {
            fields.push(b"revision".to_vec());
            fields.push(commit.as_bytes().to_vec());
        }
        SpecificationSnapshotSource::Worktree {
            repository,
            selected_path,
            head_commit,
            dirty_paths,
            ..
        } => {
            fields.push(b"worktree".to_vec());
            fields.push(head_commit.as_bytes().to_vec());
            fields.push(
                selected_path
                    .strip_prefix(repository)
                    .map(path_text)
                    .unwrap_or_else(|_| path_text(selected_path))
                    .into_bytes(),
            );
            for path in dirty_paths {
                fields.push(path_text(path).into_bytes());
            }
        }
    }
    for candidate in &candidates {
        fields.push(candidate.id.as_str().as_bytes().to_vec());
        fields.push(candidate.content_digest.as_bytes().to_vec());
    }
    let digest = format!(
        "{DIGEST_PREFIX}{}",
        digest_hex(
            "design-specification-snapshot-v1",
            fields.iter().map(Vec::as_slice)
        )
    );
    SpecificationSnapshot {
        source,
        candidates,
        digest,
    }
}

fn canonical_path(path: &Path) -> Result<PathBuf, SpecificationScanError> {
    fs::canonicalize(path).map_err(|error| SpecificationScanError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

fn repository_root(path: &Path) -> Result<PathBuf, SpecificationScanError> {
    let bytes = git(
        path,
        "discover specification repository",
        &["rev-parse", "--show-toplevel"],
    )?;
    let text = String::from_utf8(bytes)
        .map_err(|_| SpecificationScanError::NonUtf8GitOutput("discover repository"))?;
    canonical_path(Path::new(text.trim()))
}

fn resolve_commit(repository: &Path, revision: &str) -> Result<String, SpecificationScanError> {
    let commit_expression = format!("{revision}^{{commit}}");
    let bytes = git(
        repository,
        "resolve specification revision",
        &["rev-parse", "--verify", &commit_expression],
    )?;
    String::from_utf8(bytes)
        .map(|value| value.trim().to_owned())
        .map_err(|_| SpecificationScanError::NonUtf8GitOutput("resolve revision"))
}

fn revision_markdown_paths(
    repository: &Path,
    commit: &str,
) -> Result<Vec<PathBuf>, SpecificationScanError> {
    let bytes = git(
        repository,
        "list specification revision documents",
        &["ls-tree", "-r", "-z", "--name-only", commit],
    )?;
    let mut paths = Vec::new();
    for encoded in bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
    {
        let text = std::str::from_utf8(encoded)
            .map_err(|_| SpecificationScanError::NonUtf8GitOutput("list revision documents"))?;
        let path = PathBuf::from(text);
        if is_markdown(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn worktree_dirty_paths(
    repository: &Path,
    relative_selection: &Path,
) -> Result<Vec<PathBuf>, SpecificationScanError> {
    let pathspec = if relative_selection.as_os_str().is_empty() {
        "."
    } else {
        relative_selection
            .to_str()
            .ok_or(SpecificationScanError::NonUtf8GitOutput(
                "select worktree path",
            ))?
    };
    let bytes = git(
        repository,
        "inspect specification worktree",
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            pathspec,
        ],
    )?;
    parse_dirty_paths(&bytes)
}

fn parse_dirty_paths(bytes: &[u8]) -> Result<Vec<PathBuf>, SpecificationScanError> {
    let records = bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .collect::<Vec<_>>();
    let mut paths = Vec::new();
    let mut index = 0;
    while index < records.len() {
        let record = records[index];
        if record.len() < 4 || record[2] != b' ' {
            return Err(SpecificationScanError::MalformedGitStatus);
        }
        let status = &record[..2];
        paths.push(PathBuf::from(
            String::from_utf8_lossy(&record[3..]).into_owned(),
        ));
        index += 1;
        if status.iter().any(|byte| matches!(byte, b'R' | b'C')) {
            let original = records
                .get(index)
                .ok_or(SpecificationScanError::MalformedGitStatus)?;
            paths.push(PathBuf::from(
                String::from_utf8_lossy(original).into_owned(),
            ));
            index += 1;
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn collect_worktree_markdown(
    selected_path: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), SpecificationScanError> {
    let metadata =
        fs::symlink_metadata(selected_path).map_err(|error| SpecificationScanError::Io {
            path: selected_path.to_path_buf(),
            message: error.to_string(),
        })?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    if metadata.is_file() {
        if is_markdown(selected_path) {
            files.push(selected_path.to_path_buf());
        }
        return Ok(());
    }
    if !metadata.is_dir() {
        return Ok(());
    }

    let mut entries = fs::read_dir(selected_path)
        .map_err(|error| SpecificationScanError::Io {
            path: selected_path.to_path_buf(),
            message: error.to_string(),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| SpecificationScanError::Io {
            path: selected_path.to_path_buf(),
            message: error.to_string(),
        })?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if entry.file_name() == OsStr::new(".git") {
            continue;
        }
        collect_worktree_markdown(&entry.path(), files)?;
    }
    Ok(())
}

fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension
            .to_str()
            .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "md" | "markdown"))
    })
}

fn path_text(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn git(
    repository: &Path,
    operation: &'static str,
    args: &[&str],
) -> Result<Vec<u8>, SpecificationScanError> {
    // A scan only reads: `git status` would otherwise rewrite the index, and in
    // the engine checkout that reruns the engine-identity build script.
    let output = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|error| SpecificationScanError::Git {
            operation,
            message: error.to_string(),
        })?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(SpecificationScanError::Git {
            operation,
            message: if message.is_empty() {
                format!("Git exited with {}", output.status)
            } else {
                message
            },
        })
    }
}

fn digest_hex<'a>(domain: &str, fields: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut hasher = Sha256::new();
    hasher.update((domain.len() as u64).to_be_bytes());
    hasher.update(domain.as_bytes());
    for field in fields {
        hasher.update((field.len() as u64).to_be_bytes());
        hasher.update(field);
    }
    let digest = hasher.finalize();
    let mut value = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(&mut value, "{byte:02x}").expect("writing to a string cannot fail");
    }
    value
}
