use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus},
    str::Utf8Error,
};

use acacia_asset::hash_file;
use acacia_engine_identity::{EngineBuildIdentity, capture};

/// The names under `vendor/` that hold download caches and repository
/// metadata, not sources.
const VENDOR_CACHE_NAMES: [&str; 5] = [".git", ".repos", ".staging", ".lock", ".cache"];

#[derive(Debug, thiserror::Error)]
pub enum EngineSnapshotError {
    #[error("{0}")]
    IO(#[from] io::Error),
    #[error("create engine snapshot {}: {source}", path.display())]
    Create {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{0}")]
    Capture(#[from] capture::CaptureError),
    #[error("{0}")]
    Utf8(#[from] Utf8Error),
    #[error("git ls-files failed with {status}: {stderr}")]
    GitLsFiles { status: ExitStatus, stderr: String },
    #[error("tracked engine source file is missing: {}", path.display())]
    MissingTrackedFile { path: PathBuf },
    #[error("the engine source has no vendor/ directory: {}", path.display())]
    MissingVendor { path: PathBuf },
    #[error("engine source symlink escapes the source root: {}", path.display())]
    SymlinkEscapes { path: PathBuf },
    #[error("engine source contains a symlink cycle")]
    SymlinkCycle,
    #[error("unsupported engine source entry: {}", path.display())]
    UnsupportedEntry { path: PathBuf },
    #[error("engine source inventory escaped the source root")]
    InventoryEscaped,
    #[error("source changed while retaining {}", path.display())]
    ChangedWhileRetaining { path: PathBuf },
    #[error("engine source changed while it was being retained")]
    ChangedDuringRetain,
}

/// What `retain` copied: the engine identity of the source and the digest of
/// each copied file.
#[derive(Debug)]
pub struct RetainedSource {
    pub identity: EngineBuildIdentity,
    pub files: BTreeMap<PathBuf, String>,
}

/// Copies the engine source at `root` into the new directory `destination`:
/// every file Git tracks, with its working-tree content, and `vendor/`.
/// Every copied file is checked against the digest taken before the copy, and
/// the source and its identity must be unchanged afterwards. The stamp is the
/// caller's to write.
pub fn retain(root: &Path, destination: &Path) -> Result<RetainedSource, EngineSnapshotError> {
    fs::create_dir(destination).map_err(|source| EngineSnapshotError::Create {
        path: destination.to_path_buf(),
        source,
    })?;
    let identity = capture::from_source(root)?;
    let before = inventory(root)?;
    for (relative, digest) in &before {
        let output = destination.join(relative);
        fs::create_dir_all(output.parent().expect("a source file has a parent"))?;
        fs::copy(root.join(relative), &output)?;
        if hash_file(&output)?.to_string() != *digest {
            return Err(EngineSnapshotError::ChangedWhileRetaining { path: relative.clone() });
        }
    }
    if inventory(root)? != before || capture::from_source(root)? != identity {
        return Err(EngineSnapshotError::ChangedDuringRetain);
    }
    Ok(RetainedSource {
        identity,
        files: before,
    })
}

/// The digest of each file of the engine source at `root`. In a Git checkout
/// that is every tracked file, which must all exist, and `vendor/`, which
/// must exist; a tree without `.git`, such as a retained copy, is every file
/// in it.
pub fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, String>, EngineSnapshotError> {
    let root = root.canonicalize()?;
    let mut paths = BTreeSet::new();
    if root.join(".git").exists() {
        for relative in tracked(&root)? {
            if !root.join(&relative).exists() {
                return Err(EngineSnapshotError::MissingTrackedFile { path: relative });
            }
            collect(&root, &relative, &mut paths, &mut BTreeSet::new(), false)?;
        }
        if !root.join("vendor").is_dir() {
            return Err(EngineSnapshotError::MissingVendor {
                path: root.join("vendor"),
            });
        }
        collect(&root, Path::new("vendor"), &mut paths, &mut BTreeSet::new(), true)?;
    } else {
        collect(&root, Path::new(""), &mut paths, &mut BTreeSet::new(), false)?;
    }
    paths
        .into_iter()
        .map(|relative| {
            let digest = hash_file(&root.join(&relative))?.to_string();
            Ok((relative, digest))
        })
        .collect()
}

fn tracked(root: &Path) -> Result<Vec<PathBuf>, EngineSnapshotError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "--cached", "-z"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .output()?;
    if !output.status.success() {
        return Err(EngineSnapshotError::GitLsFiles {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    let mut files = Vec::new();
    for path in output.stdout.split(|byte| *byte == 0).filter(|path| !path.is_empty()) {
        let relative = PathBuf::from(std::str::from_utf8(path)?);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(EngineSnapshotError::InventoryEscaped);
        }
        files.push(relative);
    }
    Ok(files)
}

fn collect(
    root: &Path,
    relative: &Path,
    paths: &mut BTreeSet<PathBuf>,
    ancestors: &mut BTreeSet<PathBuf>,
    skip_vendor_caches: bool,
) -> Result<(), EngineSnapshotError> {
    if skip_vendor_caches
        && relative
            .components()
            .any(|part| VENDOR_CACHE_NAMES.iter().any(|name| part.as_os_str() == *name))
    {
        return Ok(());
    }
    let path = root.join(relative);
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(root) {
        return Err(EngineSnapshotError::SymlinkEscapes {
            path: relative.to_path_buf(),
        });
    }
    if path.is_file() {
        paths.insert(relative.to_path_buf());
    } else if path.is_dir() {
        if !ancestors.insert(canonical.clone()) {
            return Err(EngineSnapshotError::SymlinkCycle);
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            collect(
                root,
                &relative.join(entry.file_name()),
                paths,
                ancestors,
                skip_vendor_caches,
            )?;
        }
        ancestors.remove(&canonical);
    } else {
        return Err(EngineSnapshotError::UnsupportedEntry {
            path: relative.to_path_buf(),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/native_plugins/engine_snapshot.rs"]
pub(crate) mod tests;
