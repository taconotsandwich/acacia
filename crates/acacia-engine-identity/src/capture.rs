use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Output},
    string::{FromUtf8Error, String},
    vec::Vec,
};

use crate::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, EngineBuildIdentity, EngineIdentityError};

/// Why capturing, reading, writing, or validating an engine build identity failed.
#[derive(Debug)]
pub enum CaptureError {
    Canonicalize {
        path: PathBuf,
        source: io::Error,
    },
    NotCheckoutRoot {
        root: PathBuf,
        toplevel: PathBuf,
    },
    ReadManifest {
        path: PathBuf,
        source: io::Error,
    },
    ParseManifest {
        path: PathBuf,
        source: toml::de::Error,
    },
    MissingPackageVersion {
        path: PathBuf,
    },
    InvalidIdentity(EngineIdentityError),
    ReadStamp {
        path: PathBuf,
        source: io::Error,
    },
    ParseStamp {
        path: PathBuf,
        source: serde_json::Error,
    },
    SerializeIdentity(serde_json::Error),
    WriteStamp {
        path: PathBuf,
        source: io::Error,
    },
    IdentityChanged {
        expected: EngineBuildIdentity,
        actual: EngineBuildIdentity,
    },
    GitSpawn(io::Error),
    GitNonZeroExit {
        status: ExitStatus,
        stderr: String,
    },
    GitOutputUtf8(FromUtf8Error),
}

impl From<EngineIdentityError> for CaptureError {
    fn from(error: EngineIdentityError) -> Self {
        Self::InvalidIdentity(error)
    }
}

impl fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canonicalize { path, source } => write!(formatter, "canonicalize {}: {source}", path.display()),
            Self::NotCheckoutRoot { .. } => formatter.write_str("engine source must be the root of its Git checkout"),
            Self::ReadManifest { path, source } => write!(formatter, "read {}: {source}", path.display()),
            Self::ParseManifest { path, source } => write!(formatter, "parse {}: {source}", path.display()),
            Self::MissingPackageVersion { .. } => {
                formatter.write_str("engine identity package must declare its release version")
            }
            Self::InvalidIdentity(source) => fmt::Display::fmt(source, formatter),
            Self::ReadStamp { path, source } => {
                write!(formatter, "read engine identity {}: {source}", path.display())
            }
            Self::ParseStamp { path, source } => {
                write!(formatter, "invalid engine identity {}: {source}", path.display())
            }
            Self::SerializeIdentity(source) => write!(formatter, "serialize engine identity: {source}"),
            Self::WriteStamp { path, source } => {
                write!(formatter, "write engine identity {}: {source}", path.display())
            }
            Self::IdentityChanged { expected, actual } => write!(
                formatter,
                "engine identity changed during compilation: expected {expected}, found {actual}; rebuild with stable engine sources"
            ),
            Self::GitSpawn(source) => write!(formatter, "read engine Git identity: {source}"),
            Self::GitNonZeroExit { stderr, .. } => write!(formatter, "read engine Git identity: {stderr}"),
            Self::GitOutputUtf8(source) => write!(formatter, "decode engine Git identity output: {source}"),
        }
    }
}

impl std::error::Error for CaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Canonicalize { source, .. }
            | Self::ReadManifest { source, .. }
            | Self::ReadStamp { source, .. }
            | Self::WriteStamp { source, .. }
            | Self::GitSpawn(source) => Some(source),
            Self::ParseManifest { source, .. } => Some(source),
            Self::InvalidIdentity(source) => Some(source),
            Self::ParseStamp { source, .. } | Self::SerializeIdentity(source) => Some(source),
            Self::GitOutputUtf8(source) => Some(source),
            Self::NotCheckoutRoot { .. }
            | Self::MissingPackageVersion { .. }
            | Self::IdentityChanged { .. }
            | Self::GitNonZeroExit { .. } => None,
        }
    }
}

/// Source checkouts own their current identity. Exported source distributions
/// carry the producer's stamp alongside Cargo.toml.
pub fn from_source(root: &Path) -> Result<EngineBuildIdentity, CaptureError> {
    from_source_with(root, Command::output)
}

pub fn from_source_with(
    root: &Path,
    mut run: impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<EngineBuildIdentity, CaptureError> {
    if !root.join(".git").exists() {
        return read(&root.join(ENGINE_IDENTITY_FILE));
    }
    let top = git(root, &["rev-parse", "--show-toplevel"], &mut run)?;
    let top_path = Path::new(top.trim());
    let canonical_top = top_path.canonicalize().map_err(|source| CaptureError::Canonicalize {
        path: top_path.to_path_buf(),
        source,
    })?;
    let canonical_root = root.canonicalize().map_err(|source| CaptureError::Canonicalize {
        path: root.to_path_buf(),
        source,
    })?;
    if canonical_top != canonical_root {
        return Err(CaptureError::NotCheckoutRoot {
            root: canonical_root,
            toplevel: canonical_top,
        });
    }
    let commit = git(root, &["rev-parse", "--verify", "HEAD^{commit}"], &mut run)?;
    let status = git(root, &["status", "--porcelain=v1", "--untracked-files=no"], &mut run)?;
    let manifest_path = root.join("crates/acacia-engine-identity/Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path).map_err(|source| CaptureError::ReadManifest {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest: toml::Value = toml::from_str(&manifest).map_err(|source| CaptureError::ParseManifest {
        path: manifest_path.clone(),
        source,
    })?;
    let version = manifest
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .ok_or(CaptureError::MissingPackageVersion { path: manifest_path })?;
    Ok(EngineBuildIdentity::new(
        version.into(),
        commit.trim().into(),
        !status.is_empty(),
    )?)
}

/// Files whose change can move HEAD or the dirty flag: HEAD, the index, HEAD's
/// reflog, the packed refs and HEAD's branch ref. A linked worktree's HEAD and
/// index are its own; its refs are shared. Only existing paths are returned,
/// because Cargo reruns a build script on every build while a watched path is
/// missing. Exported sources change only through their stamp.
pub fn rerun_inputs(root: &Path) -> Result<Vec<PathBuf>, CaptureError> {
    if !root.join(".git").exists() {
        return Ok(Vec::from([root.join(ENGINE_IDENTITY_FILE)]));
    }
    let mut run = Command::output;
    let head = git(root, &["rev-parse", "--symbolic-full-name", "HEAD"], &mut run)?;
    // A detached HEAD names itself and has no branch ref.
    let branch = Some(head.trim()).filter(|name| *name != "HEAD");
    let mut args = Vec::from(["rev-parse", "--path-format=absolute"]);
    for path in ["HEAD", "index", "logs/HEAD", "packed-refs", "reftable"]
        .into_iter()
        .chain(branch)
    {
        args.extend(["--git-path", path]);
    }
    let mut inputs: Vec<PathBuf> = git(root, &args, &mut run)?
        .lines()
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .collect();
    inputs.sort();
    inputs.dedup();
    Ok(inputs)
}

pub fn read(path: &Path) -> Result<EngineBuildIdentity, CaptureError> {
    let bytes = fs::read(path).map_err(|source| CaptureError::ReadStamp {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| CaptureError::ParseStamp {
        path: path.to_path_buf(),
        source,
    })
}

pub fn write(path: &Path, identity: &EngineBuildIdentity) -> Result<(), CaptureError> {
    let bytes = serde_json::to_vec_pretty(identity).map_err(CaptureError::SerializeIdentity)?;
    if fs::read(path).ok().as_deref() != Some(&bytes) {
        fs::write(path, bytes).map_err(|source| CaptureError::WriteStamp {
            path: path.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

pub fn configure(command: &mut Command, identity: &EngineBuildIdentity) -> Result<(), CaptureError> {
    let encoded = serde_json::to_string(identity).map_err(CaptureError::SerializeIdentity)?;
    command.env(ENGINE_IDENTITY_ENV, encoded);
    Ok(())
}

pub fn require_unchanged(root: &Path, expected: &EngineBuildIdentity) -> Result<(), CaptureError> {
    let actual = from_source(root)?;
    if &actual != expected {
        return Err(CaptureError::IdentityChanged {
            expected: expected.clone(),
            actual,
        });
    }
    Ok(())
}

fn git(
    root: &Path,
    args: &[&str],
    run: &mut impl FnMut(&mut Command) -> io::Result<Output>,
) -> Result<String, CaptureError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(args)
        // A caller's Git environment must not redirect identity to a game repo.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env("GIT_OPTIONAL_LOCKS", "0");
    let output = run(&mut command).map_err(CaptureError::GitSpawn)?;
    if !output.status.success() {
        return Err(CaptureError::GitNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().into(),
        });
    }
    String::from_utf8(output.stdout).map_err(CaptureError::GitOutputUtf8)
}
