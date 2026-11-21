use super::{Artifact, Baseline, Run, namespace, read};
use acacia_file_lock::{FileLock, TryLockError};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

pub(in crate::bench) fn reserve(home: &Path) -> Result<FileLock, String> {
    namespace::reserve(home)
}

struct Namespace {
    directory: PathBuf,
    active: bool,
    stale: bool,
    _reservation: Option<FileLock>,
}

#[derive(Default)]
struct Reachable {
    artifacts: BTreeSet<PathBuf>,
    runs: BTreeSet<OsString>,
    objects: BTreeSet<OsString>,
}

impl Reachable {
    fn artifact(&mut self, containers: &[PathBuf], artifact: &Artifact) -> Result<(), String> {
        identity(&artifact.id)?;
        let valid = containers.iter().any(|container| {
            artifact
                .directory
                .strip_prefix(container)
                .is_ok_and(|relative| {
                    let mut components = relative.components();
                    matches!(components.next(), Some(Component::Normal(_)))
                        && components.next().is_none()
                })
        });
        if !valid {
            return Err(format!(
                "retained artifact {} directory is outside benchmark storage: {}",
                artifact.id,
                artifact.directory.display()
            ));
        }
        self.artifacts.insert(artifact.directory.clone());
        for program in &artifact.programs {
            for path in [&program.executable, &program.working_directory] {
                for container in containers {
                    if let Ok(relative) = path.strip_prefix(container)
                        && let Some(Component::Normal(name)) = relative.components().next()
                    {
                        self.artifacts.insert(container.join(name));
                    }
                }
            }
        }
        Ok(())
    }

    fn run(&mut self, containers: &[PathBuf], run: &Run) -> Result<(), String> {
        self.runs.insert(identity(&run.id)?);
        self.artifact(containers, &run.artifact)
    }
}

fn identity(value: &str) -> Result<OsString, String> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!("invalid retained benchmark identity {value:?}"));
    }
    Ok(value.into())
}

/// Collect only under the short shared-store lock. Other active namespaces
/// retain their unpublished preparations as well as their published roots.
pub(in crate::bench) fn prune(home: &Path) -> Result<(), String> {
    let global = namespace::global(home);
    let _shared = namespace::reserve_shared(&global)?;
    let namespaces = namespaces(&global, home)?;
    let mut containers = vec![global.join("artifacts"), global.join("baseline-inputs")];
    containers.extend(
        namespaces
            .iter()
            .map(|scope| scope.directory.join("artifacts")),
    );
    let mut reachable = Reachable::default();
    for path in manifests(&global.join("baselines"), true)? {
        reachable.run(&containers, &read::<Baseline>(&path)?.run)?;
    }
    for scope in &namespaces {
        if scope.active {
            for entry in entries(&scope.directory.join("artifacts"))? {
                reachable.artifacts.insert(entry.path());
            }
        } else if !scope.stale {
            roots(&scope.directory, &containers, &mut reachable)?;
        }
    }
    if global == home {
        roots(home, &containers, &mut reachable)?;
    }
    collect_objects(&mut reachable)?;
    for scope in namespaces {
        if scope.active {
            continue;
        }
        if scope.stale {
            if reachable
                .artifacts
                .iter()
                .any(|path| path.starts_with(&scope.directory))
            {
                return Err(format!(
                    "cannot prune stale namespace {}: a live baseline still references its inputs",
                    scope.directory.display()
                ));
            }
            let directory = scope.directory.clone();
            drop(scope);
            fs::remove_dir_all(&directory).map_err(|error| {
                format!("prune stale namespace {}: {error}", directory.display())
            })?;
        } else {
            sweep_namespace(&scope.directory, &reachable)?;
        }
    }
    if global == home {
        sweep_namespace(home, &reachable)?;
    }
    sweep_paths(&global.join("baseline-inputs"), &reachable.artifacts)?;
    sweep(&global.join("objects"), &reachable.objects)?;
    Ok(())
}

fn namespaces(global: &Path, current: &Path) -> Result<Vec<Namespace>, String> {
    let mut scopes = Vec::new();
    for entry in entries(&global.join("namespaces"))? {
        let directory = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect namespace {}: {error}", directory.display()))?;
        if !kind.is_dir() || kind.is_symlink() {
            return Err(format!(
                "benchmark namespace is not a real directory: {}",
                directory.display()
            ));
        }
        let reservation = if directory == current {
            None
        } else {
            namespace::try_reserve(&directory)?
        };
        let active = directory != current && reservation.is_none();
        let stale = directory != current && !active && missing_worktree(&directory)?;
        scopes.push(Namespace {
            directory,
            active,
            stale,
            _reservation: reservation,
        });
    }
    Ok(scopes)
}

fn missing_worktree(directory: &Path) -> Result<bool, String> {
    if let Some(lease) = namespace::registered_job_lease(directory)? {
        let file = match fs::OpenOptions::new().read(true).write(true).open(&lease) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
            Err(error) => {
                return Err(format!(
                    "open CI job lease {} for namespace {}: {error}",
                    lease.display(),
                    directory.display()
                ));
            }
        };
        return match FileLock::try_lock(file) {
            Ok(_) => Ok(true),
            Err(TryLockError::WouldBlock(_)) => Ok(false),
            Err(TryLockError::Error(error)) => Err(format!(
                "probe CI job lease {} for namespace {}: {error}",
                lease.display(),
                directory.display()
            )),
        };
    }
    let root = namespace::worktree(directory)?;
    match fs::metadata(&root) {
        Ok(metadata) => Ok(!metadata.is_dir()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let Some(directory) = namespace::registered_git_directory(directory)? else {
                return Ok(true);
            };
            match fs::metadata(&directory) {
                Ok(metadata) => Ok(!metadata.is_dir()),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
                Err(error) => Err(format!(
                    "inspect worktree {} Git directory {}: {error}",
                    root.display(),
                    directory.display()
                )),
            }
        }
        Err(error) => Err(format!(
            "inspect namespace {} worktree {}: {error}",
            directory.display(),
            root.display()
        )),
    }
}

fn roots(home: &Path, containers: &[PathBuf], reachable: &mut Reachable) -> Result<(), String> {
    for path in manifests(&home.join("prepared"), false)? {
        reachable.artifact(containers, &read::<Artifact>(&path)?)?;
    }
    for path in manifests(&home.join("runs"), false)? {
        reachable.run(containers, &read::<Run>(&path)?)?;
    }
    Ok(())
}

fn collect_objects(reachable: &mut Reachable) -> Result<(), String> {
    for artifact in &reachable.artifacts {
        match fs::symlink_metadata(artifact) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("inspect {}: {error}", artifact.display())),
            Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
                return Err(format!(
                    "retained artifact is not a real directory: {}",
                    artifact.display()
                ));
            }
            Ok(_) => {}
        }
        let inventory = artifact.join("objects.json");
        match fs::symlink_metadata(&inventory) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("inspect {}: {error}", inventory.display())),
            Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
                return Err(format!(
                    "benchmark object inventory is not a real file: {}",
                    inventory.display()
                ));
            }
            Ok(_) => {}
        }
        let objects: BTreeMap<String, String> = read(&inventory)?;
        for object in objects.values() {
            if object.len() != 64 || !object.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(format!(
                    "invalid object identity {object:?} in {}",
                    inventory.display()
                ));
            }
            reachable.objects.insert(object.into());
        }
    }
    Ok(())
}

fn sweep_namespace(home: &Path, reachable: &Reachable) -> Result<(), String> {
    sweep_paths(&home.join("artifacts"), &reachable.artifacts)?;
    sweep(&home.join("raw"), &reachable.runs)?;
    sweep(&home.join("workspaces"), &BTreeSet::new())
}

fn entries(directory: &Path) -> Result<Vec<fs::DirEntry>, String> {
    match fs::symlink_metadata(directory) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("inspect {}: {error}", directory.display())),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(format!(
                "benchmark retention directory is not a real directory: {}",
                directory.display()
            ));
        }
        Ok(_) => {}
    }
    fs::read_dir(directory)
        .map_err(|error| format!("list {}: {error}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("read {}: {error}", directory.display()))
}

fn manifests(directory: &Path, recursive: bool) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for entry in entries(directory)? {
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", path.display()))?;
        if kind.is_symlink() {
            return Err(format!(
                "benchmark retention manifest must not be a symlink: {}",
                path.display()
            ));
        }
        if recursive && kind.is_dir() {
            paths.extend(manifests(&path, true)?);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "json")
        {
            paths.push(path);
        }
    }
    Ok(paths)
}

fn sweep_paths(directory: &Path, keep: &BTreeSet<PathBuf>) -> Result<(), String> {
    for entry in entries(directory)? {
        if !keep.contains(&entry.path()) {
            remove(entry)?;
        }
    }
    Ok(())
}

fn sweep(directory: &Path, keep: &BTreeSet<OsString>) -> Result<(), String> {
    for entry in entries(directory)? {
        if !keep.contains(&entry.file_name()) {
            remove(entry)?;
        }
    }
    Ok(())
}

fn remove(entry: fs::DirEntry) -> Result<(), String> {
    let path = entry.path();
    let kind = entry
        .file_type()
        .map_err(|error| format!("inspect {}: {error}", path.display()))?;
    if kind.is_dir() {
        fs::remove_dir_all(&path)
    } else {
        fs::remove_file(&path)
    }
    .map_err(|error| format!("prune benchmark storage {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "../../tests/bench/storage/retention.rs"]
mod tests;
