use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Output},
    string::{FromUtf8Error, String},
    vec::Vec,
};

use crate::{ENGINE_IDENTITY_ENV, ENGINE_IDENTITY_FILE, EngineBuildIdentity, EngineIdentityError};

/// Why capturing, reading, writing, or validating an engine build identity failed.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("canonicalize {}: {source}", path.display())]
    Canonicalize { path: PathBuf, source: io::Error },
    #[error("engine source must be the root of its Git checkout")]
    NotCheckoutRoot { root: PathBuf, toplevel: PathBuf },
    #[error("read {}: {source}", path.display())]
    ReadManifest { path: PathBuf, source: io::Error },
    #[error("parse {}: {source}", path.display())]
    ParseManifest { path: PathBuf, source: toml::de::Error },
    #[error("engine identity package must declare its release version")]
    MissingPackageVersion { path: PathBuf },
    #[error("{0}")]
    InvalidIdentity(#[from] EngineIdentityError),
    #[error("read engine identity {}: {source}", path.display())]
    ReadStamp { path: PathBuf, source: io::Error },
    #[error("invalid engine identity {}: {source}", path.display())]
    ParseStamp { path: PathBuf, source: serde_json::Error },
    #[error("serialize engine identity: {0}")]
    SerializeIdentity(#[source] serde_json::Error),
    #[error("write engine identity {}: {source}", path.display())]
    WriteStamp { path: PathBuf, source: io::Error },
    #[error(
        "engine identity changed during compilation: expected {expected}, found {actual}; rebuild with stable engine sources"
    )]
    IdentityChanged {
        expected: EngineBuildIdentity,
        actual: EngineBuildIdentity,
    },
    #[error("read engine Git identity: {0}")]
    GitSpawn(#[source] io::Error),
    #[error("read engine Git identity: {stderr}")]
    GitNonZeroExit { status: ExitStatus, stderr: String },
    #[error("decode engine Git identity output: {0}")]
    GitOutputUtf8(#[source] FromUtf8Error),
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
