use std::{
    collections::BTreeSet,
    fmt, fs,
    io::{self, BufRead as _, BufReader, Read as _, Seek as _},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use serde_json::Value;
use sha2::{Digest as _, Sha256};

#[derive(Debug)]
pub enum ArtifactError {
    BuildSpawn {
        label: String,
        source: io::Error,
    },
    MissingStdoutPipe {
        label: String,
    },
    ReadBuildOutput {
        label: String,
        source: io::Error,
    },
    WaitBuild {
        label: String,
        source: io::Error,
    },
    BuildNonZeroExit {
        label: String,
        status: ExitStatus,
    },
    MissingBuildFinished {
        label: String,
        observed: Option<bool>,
    },
    MissingArtifactExecutable {
        label: String,
    },
    MissingBuildFinishedSuccess,
    DuplicateBuildFinished,
    OpenSource {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    InspectSource {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    InvalidSourceFile {
        label: String,
        path: PathBuf,
    },
    DestinationMissingParent {
        label: String,
        path: PathBuf,
    },
    CreateDestinationDir {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    HashSource {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    VerifyPublished {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    RewindSource {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    CreateTemporary {
        label: String,
        dir: PathBuf,
        source: io::Error,
    },
    CopyToTemporary {
        label: String,
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    SourceChangedSize {
        label: String,
        path: PathBuf,
    },
    HashStaged {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    StagedDigestMismatch {
        label: String,
        path: PathBuf,
    },
    PreservePermissions {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    SyncTemporary {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    PersistExecutable {
        label: String,
        path: PathBuf,
        source: tempfile::PathPersistError,
    },
    CanonicalizeArtifact {
        label: String,
        path: PathBuf,
        source: io::Error,
    },
    CanonicalizeRoot {
        root: PathBuf,
        source: io::Error,
    },
    ArtifactEscapesRoot {
        label: String,
        path: PathBuf,
        root: PathBuf,
    },
}

impl fmt::Display for ArtifactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuildSpawn { label, source } => write!(f, "start {label} build: {source}"),
            Self::MissingStdoutPipe { label } => write!(f, "{label} build has no stdout pipe"),
            Self::ReadBuildOutput { label, source } => write!(f, "read {label} build output: {source}"),
            Self::WaitBuild { label, source } => write!(f, "wait for {label} build: {source}"),
            Self::BuildNonZeroExit { label, status } => write!(f, "{label} build failed with {status}"),
            Self::MissingBuildFinished { label, observed } => {
                write!(
                    f,
                    "{label} build omitted a successful build-finished message: {observed:?}"
                )
            }
            Self::MissingArtifactExecutable { label } => write!(f, "{label} compiler artifact has no executable path"),
            Self::MissingBuildFinishedSuccess => f.write_str("Cargo build-finished message has no success value"),
            Self::DuplicateBuildFinished => f.write_str("Cargo emitted more than one build-finished message"),
            Self::OpenSource { label, path, source } => write!(f, "open {label} {}: {source}", path.display()),
            Self::InspectSource { label, path, source } => write!(f, "inspect {label} {}: {source}", path.display()),
            Self::InvalidSourceFile { label, path } => {
                write!(f, "{label} {} is not a nonempty regular file", path.display())
            }
            Self::DestinationMissingParent { label, path } => {
                write!(f, "{label} destination {} has no parent", path.display())
            }
            Self::CreateDestinationDir { label, path, source } => {
                write!(f, "create {label} destination {}: {source}", path.display())
            }
            Self::HashSource { label, path, source } => write!(f, "hash {label} source {}: {source}", path.display()),
            Self::VerifyPublished { label, path, source } => {
                write!(f, "verify published {label} {}: {source}", path.display())
            }
            Self::RewindSource { label, path, source } => {
                write!(f, "rewind {label} source {}: {source}", path.display())
            }
            Self::CreateTemporary { label, dir, source } => {
                write!(f, "create {label} temporary in {}: {source}", dir.display())
            }
            Self::CopyToTemporary {
                label,
                from,
                to,
                source,
            } => write!(f, "copy {label} {} to {}: {source}", from.display(), to.display()),
            Self::SourceChangedSize { label, path } => {
                write!(f, "{label} {} changed size during staging", path.display())
            }
            Self::HashStaged { label, path, source } => write!(f, "hash staged {label} {}: {source}", path.display()),
            Self::StagedDigestMismatch { label, path } => {
                write!(f, "staged {label} does not match its source {}", path.display())
            }
            Self::PreservePermissions { label, path, source } => {
                write!(f, "preserve {label} permissions at {}: {source}", path.display())
            }
            Self::SyncTemporary { label, path, source } => {
                write!(f, "synchronize {label} {}: {source}", path.display())
            }
            Self::PersistExecutable { label, path, source } => {
                write!(f, "publish {label} {}: {source}", path.display())
            }
            Self::CanonicalizeArtifact { label, path, source } => {
                write!(f, "canonicalize {label} {}: {source}", path.display())
            }
            Self::CanonicalizeRoot { root, source } => write!(f, "canonicalize {}: {source}", root.display()),
            Self::ArtifactEscapesRoot { label, path, root } => {
                write!(f, "{label} {} escapes {}", path.display(), root.display())
            }
        }
    }
}

impl std::error::Error for ArtifactError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BuildSpawn { source, .. }
            | Self::ReadBuildOutput { source, .. }
            | Self::WaitBuild { source, .. }
            | Self::OpenSource { source, .. }
            | Self::InspectSource { source, .. }
            | Self::CreateDestinationDir { source, .. }
            | Self::HashSource { source, .. }
            | Self::VerifyPublished { source, .. }
            | Self::RewindSource { source, .. }
            | Self::CreateTemporary { source, .. }
            | Self::CopyToTemporary { source, .. }
            | Self::HashStaged { source, .. }
            | Self::PreservePermissions { source, .. }
            | Self::SyncTemporary { source, .. }
            | Self::CanonicalizeArtifact { source, .. }
            | Self::CanonicalizeRoot { source, .. } => Some(source),
            Self::PersistExecutable { source, .. } => Some(source),
            Self::MissingStdoutPipe { .. }
            | Self::BuildNonZeroExit { .. }
            | Self::MissingBuildFinished { .. }
            | Self::MissingArtifactExecutable { .. }
            | Self::MissingBuildFinishedSuccess
            | Self::DuplicateBuildFinished
            | Self::InvalidSourceFile { .. }
            | Self::DestinationMissingParent { .. }
            | Self::SourceChangedSize { .. }
            | Self::StagedDigestMismatch { .. }
            | Self::ArtifactEscapesRoot { .. } => None,
        }
    }
}

pub struct CargoArtifactSelector<'a> {
    pub label: &'a str,
    /// Cargo target names, which use underscores even when the package name uses dashes.
    pub target_names: &'a [&'a str],
    pub target_kind: &'a str,
    pub test_profile: bool,
}

impl CargoArtifactSelector<'_> {
    fn matches(&self, message: &Value) -> bool {
        let target = message.get("target");
        target
            .and_then(|target| target.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|name| self.target_names.contains(&name))
            && target
                .and_then(|target| target.get("kind"))
                .and_then(Value::as_array)
                .is_some_and(|kinds| kinds.iter().any(|kind| kind.as_str() == Some(self.target_kind)))
            && message
                .get("profile")
                .and_then(|profile| profile.get("test"))
                .and_then(Value::as_bool)
                == Some(self.test_profile)
    }
}

pub fn capture_cargo_artifacts(
    build_label: &str,
    selector: &CargoArtifactSelector<'_>,
    command: &mut Command,
) -> Result<BTreeSet<PathBuf>, ArtifactError> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|source| ArtifactError::BuildSpawn {
            label: build_label.to_owned(),
            source,
        })?;
    let stdout = child.stdout.take().ok_or_else(|| ArtifactError::MissingStdoutPipe {
        label: build_label.to_owned(),
    })?;
    let mut artifacts = BTreeSet::new();
    let mut build_finished = None;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|source| ArtifactError::ReadBuildOutput {
            label: build_label.to_owned(),
            source,
        })?;
        match serde_json::from_str::<Value>(&line) {
            Ok(message) => {
                observe_cargo_message(&message, selector, &mut artifacts, &mut build_finished)?;
            }
            Err(_) if !line.trim().is_empty() => eprintln!("{line}"),
            Err(_) => {}
        }
    }
    let status = child.wait().map_err(|source| ArtifactError::WaitBuild {
        label: build_label.to_owned(),
        source,
    })?;
    if !status.success() {
        return Err(ArtifactError::BuildNonZeroExit {
            label: build_label.to_owned(),
            status,
        });
    }
    if build_finished != Some(true) {
        return Err(ArtifactError::MissingBuildFinished {
            label: build_label.to_owned(),
            observed: build_finished,
        });
    }
    Ok(artifacts)
}

fn observe_cargo_message(
    message: &Value,
    selector: &CargoArtifactSelector<'_>,
    artifacts: &mut BTreeSet<PathBuf>,
    build_finished: &mut Option<bool>,
) -> Result<(), ArtifactError> {
    match message.get("reason").and_then(Value::as_str) {
        Some("compiler-artifact") if selector.matches(message) => {
            let executable = message.get("executable").and_then(Value::as_str).ok_or_else(|| {
                ArtifactError::MissingArtifactExecutable {
                    label: selector.label.to_owned(),
                }
            })?;
            artifacts.insert(PathBuf::from(executable));
        }
        Some("compiler-message") => {
            if let Some(rendered) = message
                .get("message")
                .and_then(|value| value.get("rendered"))
                .and_then(Value::as_str)
            {
                eprint!("{rendered}");
            }
        }
        Some("build-finished") => {
            let success = message
                .get("success")
                .and_then(Value::as_bool)
                .ok_or(ArtifactError::MissingBuildFinishedSuccess)?;
            if build_finished.replace(success).is_some() {
                return Err(ArtifactError::DuplicateBuildFinished);
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn publish_executable(label: &str, source: &Path, destination: &Path) -> Result<(), ArtifactError> {
    let mut input = fs::File::open(source).map_err(|error| ArtifactError::OpenSource {
        label: label.to_owned(),
        path: source.to_path_buf(),
        source: error,
    })?;
    let metadata = input.metadata().map_err(|error| ArtifactError::InspectSource {
        label: label.to_owned(),
        path: source.to_path_buf(),
        source: error,
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(ArtifactError::InvalidSourceFile {
            label: label.to_owned(),
            path: source.to_path_buf(),
        });
    }
    let parent = destination
        .parent()
        .ok_or_else(|| ArtifactError::DestinationMissingParent {
            label: label.to_owned(),
            path: destination.to_path_buf(),
        })?;
    fs::create_dir_all(parent).map_err(|error| ArtifactError::CreateDestinationDir {
        label: label.to_owned(),
        path: parent.to_path_buf(),
        source: error,
    })?;
    let expected = executable_digest(&mut input).map_err(|error| ArtifactError::HashSource {
        label: label.to_owned(),
        path: source.to_path_buf(),
        source: error,
    })?;
    if published_executable_matches(destination, &metadata, &expected).map_err(|error| {
        ArtifactError::VerifyPublished {
            label: label.to_owned(),
            path: destination.to_path_buf(),
            source: error,
        }
    })? {
        return Ok(());
    }
    input.rewind().map_err(|error| ArtifactError::RewindSource {
        label: label.to_owned(),
        path: source.to_path_buf(),
        source: error,
    })?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".acacia-test-artifact-")
        .tempfile_in(parent)
        .map_err(|error| ArtifactError::CreateTemporary {
            label: label.to_owned(),
            dir: parent.to_path_buf(),
            source: error,
        })?;
    let copied = io::copy(&mut input, temporary.as_file_mut()).map_err(|error| ArtifactError::CopyToTemporary {
        label: label.to_owned(),
        from: source.to_path_buf(),
        to: temporary.path().to_path_buf(),
        source: error,
    })?;
    if copied != metadata.len() {
        return Err(ArtifactError::SourceChangedSize {
            label: label.to_owned(),
            path: source.to_path_buf(),
        });
    }
    let staged = executable_digest(temporary.as_file_mut()).map_err(|error| ArtifactError::HashStaged {
        label: label.to_owned(),
        path: temporary.path().to_path_buf(),
        source: error,
    })?;
    if staged != expected {
        return Err(ArtifactError::StagedDigestMismatch {
            label: label.to_owned(),
            path: source.to_path_buf(),
        });
    }
    temporary
        .as_file()
        .set_permissions(metadata.permissions())
        .map_err(|error| ArtifactError::PreservePermissions {
            label: label.to_owned(),
            path: temporary.path().to_path_buf(),
            source: error,
        })?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| ArtifactError::SyncTemporary {
            label: label.to_owned(),
            path: temporary.path().to_path_buf(),
            source: error,
        })?;
    // Close the writer before the atomic rename makes this executable available.
    temporary
        .into_temp_path()
        .persist(destination)
        .map_err(|error| ArtifactError::PersistExecutable {
            label: label.to_owned(),
            path: destination.to_path_buf(),
            source: error,
        })
}

fn published_executable_matches(destination: &Path, source: &fs::Metadata, expected: &[u8; 32]) -> io::Result<bool> {
    let mut file = match fs::File::open(destination) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    Ok(metadata.is_file()
        && metadata.len() == source.len()
        && metadata.permissions() == source.permissions()
        && executable_digest(&mut file)? == *expected)
}

fn executable_digest(file: &mut fs::File) -> io::Result<[u8; 32]> {
    file.rewind()?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

/// The canonical `path`, when it lies inside `root`.
pub fn contained(path: &Path, root: &Path, label: &str) -> Result<PathBuf, ArtifactError> {
    let path = fs::canonicalize(path).map_err(|source| ArtifactError::CanonicalizeArtifact {
        label: label.to_owned(),
        path: path.to_path_buf(),
        source,
    })?;
    let root = fs::canonicalize(root).map_err(|source| ArtifactError::CanonicalizeRoot {
        root: root.to_path_buf(),
        source,
    })?;
    if path.starts_with(&root) {
        Ok(path)
    } else {
        Err(ArtifactError::ArtifactEscapesRoot {
            label: label.to_owned(),
            path,
            root,
        })
    }
}

#[cfg(test)]
#[path = "tests/test_artifacts/mod.rs"]
mod tests;
