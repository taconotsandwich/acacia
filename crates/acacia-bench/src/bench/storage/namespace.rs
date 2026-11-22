use acacia_file_lock::{FileLock, TryLockError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub(in crate::bench) struct Namespace {
    pub directory: PathBuf,
}

#[derive(Deserialize, Serialize)]
struct Metadata {
    root: PathBuf,
    git_directory: Option<PathBuf>,
    job_lease: Option<PathBuf>,
    attempt: Option<String>,
    operation: String,
}

#[derive(Serialize)]
struct Owner {
    pid: u32,
    operation: String,
    root: PathBuf,
    attempt: Option<String>,
    started: String,
}

impl Namespace {
    pub(in crate::bench) fn open(
        home: &Path,
        root: &Path,
        operation: &str,
    ) -> Result<Self, String> {
        let attempt = env::var("ACACIA_ATTEMPT").ok();
        let lease = env::var_os("ACACIA_BENCH_JOB_LEASE");
        let job_lease = resolve_job_lease(home, attempt.as_deref(), lease.as_deref())?;
        let directory = home.join("namespaces").join(key(root, attempt.as_deref()));
        let _shared = reserve_shared(home)?;
        let metadata = Metadata {
            root: root.to_path_buf(),
            git_directory: git_directory(root)?,
            job_lease,
            attempt,
            operation: operation.into(),
        };
        match fs::symlink_metadata(&directory) {
            Ok(kind) if kind.is_dir() && !kind.file_type().is_symlink() => {
                super::write(&directory.join("namespace.json"), &metadata)?;
            }
            Ok(_) => {
                return Err(format!(
                    "benchmark namespace is not a real directory: {}",
                    directory.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let temporary = directory.with_extension(format!("{}.tmp", super::identity()));
                let published = super::write(&temporary.join("namespace.json"), &metadata)
                    .and_then(|()| {
                        fs::rename(&temporary, &directory).map_err(|error| {
                            format!(
                                "publish benchmark namespace {} as {}: {error}",
                                temporary.display(),
                                directory.display()
                            )
                        })
                    });
                if let Err(error) = published {
                    match fs::remove_dir_all(&temporary) {
                        Ok(()) => {}
                        Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => {}
                        Err(cleanup) => {
                            return Err(format!(
                                "{error}; remove incomplete namespace {}: {cleanup}",
                                temporary.display()
                            ));
                        }
                    }
                    return Err(error);
                }
            }
            Err(error) => {
                return Err(format!(
                    "inspect benchmark namespace {}: {error}",
                    directory.display()
                ));
            }
        }
        Ok(Self { directory })
    }
}

pub(in crate::bench) fn global(home: &Path) -> PathBuf {
    home.parent()
        .filter(|parent| parent.file_name().is_some_and(|name| name == "namespaces"))
        .and_then(Path::parent)
        .unwrap_or(home)
        .to_path_buf()
}

fn key(root: &Path, attempt: Option<&str>) -> String {
    let mut digest = Sha256::new();
    digest.update(root.as_os_str().as_encoded_bytes());
    if let Some(attempt) = attempt {
        digest.update([0]);
        digest.update(attempt.as_bytes());
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn worktree(home: &Path) -> Result<PathBuf, String> {
    Ok(super::read::<Metadata>(&home.join("namespace.json"))?.root)
}

pub(super) fn registered_git_directory(home: &Path) -> Result<Option<PathBuf>, String> {
    Ok(super::read::<Metadata>(&home.join("namespace.json"))?.git_directory)
}

pub(super) fn registered_job_lease(home: &Path) -> Result<Option<PathBuf>, String> {
    Ok(super::read::<Metadata>(&home.join("namespace.json"))?.job_lease)
}

fn resolve_job_lease(
    home: &Path,
    attempt: Option<&str>,
    lease: Option<&std::ffi::OsStr>,
) -> Result<Option<PathBuf>, String> {
    let Some(lease) = lease else {
        return Ok(None);
    };
    let attempt = attempt.ok_or("ACACIA_BENCH_JOB_LEASE requires ACACIA_ATTEMPT")?;
    if attempt.is_empty()
        || !attempt
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!(
            "invalid CI benchmark attempt {attempt:?} for {}",
            home.display()
        ));
    }
    let expected = home.join("jobs").join(format!("{attempt}.lock"));
    Ok((Path::new(lease) == expected).then_some(expected))
}

fn git_directory(root: &Path) -> Result<Option<PathBuf>, String> {
    let marker = root.join(".git");
    let metadata = match fs::metadata(&marker) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "inspect worktree Git marker {}: {error}",
                marker.display()
            ));
        }
    };
    if metadata.is_dir() {
        return fs::canonicalize(&marker).map(Some).map_err(|error| {
            format!(
                "resolve worktree Git directory {}: {error}",
                marker.display()
            )
        });
    }
    let contents = fs::read_to_string(&marker)
        .map_err(|error| format!("read worktree Git marker {}: {error}", marker.display()))?;
    let directory = contents
        .trim()
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|directory| !directory.is_empty())
        .ok_or_else(|| format!("worktree Git marker has no gitdir: {}", marker.display()))?;
    let directory = PathBuf::from(directory);
    let directory = if directory.is_absolute() {
        directory
    } else {
        root.join(directory)
    };
    fs::canonicalize(&directory).map(Some).map_err(|error| {
        format!(
            "resolve worktree Git directory {}: {error}",
            directory.display()
        )
    })
}

pub(in crate::bench) fn reserve(home: &Path) -> Result<FileLock, String> {
    let metadata = home.join("namespace.json");
    let context = super::read::<Metadata>(&metadata)?;
    lock(home, "storage.lock", context)
}

pub(in crate::bench) fn reserve_shared(home: &Path) -> Result<FileLock, String> {
    lock(
        home,
        "shared.lock",
        Metadata {
            root: home.to_path_buf(),
            git_directory: None,
            job_lease: None,
            attempt: env::var("ACACIA_ATTEMPT").ok(),
            operation: "shared input insertion or collection".into(),
        },
    )
}

pub(super) fn try_reserve(home: &Path) -> Result<Option<FileLock>, String> {
    let path = home.join("storage.lock");
    match FileLock::try_lock(open_lock(&path)?) {
        Ok(lock) => {
            let mut context = super::read::<Metadata>(&home.join("namespace.json"))?;
            context.operation = "namespace garbage collection".into();
            record_owner(&path, context)?;
            Ok(Some(lock))
        }
        Err(TryLockError::WouldBlock(_)) => Ok(None),
        Err(TryLockError::Error(error)) => Err(format!(
            "reserve benchmark namespace {}: {error}",
            path.display()
        )),
    }
}

fn open_lock(path: &Path) -> Result<fs::File, String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("benchmark lock has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create lock directory {}: {error}", parent.display()))?;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("open benchmark lock {}: {error}", path.display()))
}

fn lock(home: &Path, name: &str, context: Metadata) -> Result<FileLock, String> {
    let path = home.join(name);
    let lock = match FileLock::try_lock(open_lock(&path)?) {
        Ok(lock) => lock,
        Err(TryLockError::WouldBlock(file)) => {
            let owner = fs::read_to_string(owner_path(&path))
                .unwrap_or_else(|error| format!("holder information unavailable: {error}"));
            eprintln!("WAIT benchmark lock {} held by {owner}", path.display());
            FileLock::lock(file)
                .map_err(|error| format!("reserve benchmark storage {}: {error}", path.display()))?
        }
        Err(TryLockError::Error(error)) => {
            return Err(format!(
                "reserve benchmark storage {}: {error}",
                path.display()
            ));
        }
    };
    record_owner(&path, context)?;
    Ok(lock)
}

fn owner_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".owner.json");
    name.into()
}

fn record_owner(path: &Path, context: Metadata) -> Result<(), String> {
    let owner = Owner {
        pid: std::process::id(),
        operation: context.operation,
        root: context.root,
        attempt: context.attempt,
        started: super::identity(),
    };
    super::write(&owner_path(path), &owner)
}

#[cfg(test)]
#[path = "../../tests/bench/storage/namespace.rs"]
mod tests;
