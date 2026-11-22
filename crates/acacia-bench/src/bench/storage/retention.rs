//! Retention follows published references rather than age or a fixed run count.
//! Collection runs after preparation, latest-run publication and baseline promotion.
//! Before build/run, prepared target manifests for removed registry targets (and
//! set manifests containing them) are discarded, allowing their inputs to be swept.
//!
//! Every prepared manifest and latest run in a live namespace, plus every named
//! baseline, keeps its referenced artifacts and raw run output. Unreferenced
//! artifacts, raw runs, all disposable execution workspaces, old baseline-input
//! snapshots and content objects are pruned. Baseline manifests are never aged out;
//! reason history is bounded separately during promotion.
//!
//! A namespace is stale only after its worktree and registered Git directory are
//! gone, or its CI job lease is no longer held. Stale namespaces are removed unless
//! a baseline still references their inputs. Locks protect active namespaces,
//! including unpublished preparations. Unreadable references or unsafe storage
//! shapes cause collection to skip the affected scope and shared inputs, preserving
//! evidence rather than guessing what is safe to delete.

use super::{namespace, read};
use acacia_file_lock::{FileLock, TryLockError};
use serde::Deserialize;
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

#[derive(Deserialize)]
struct ArtifactReferences {
    id: String,
    directory: PathBuf,
    #[serde(default)]
    programs: Vec<ProgramReferences>,
}

#[derive(Deserialize)]
struct ProgramReferences {
    target: Option<String>,
    executable: PathBuf,
    working_directory: PathBuf,
}

#[derive(Deserialize)]
struct RunReferences {
    id: String,
    artifact: ArtifactReferences,
}

#[derive(Deserialize)]
struct BaselineReferences {
    run: RunReferences,
}

pub(in crate::bench) fn prune_current_targets(
    home: &Path,
    targets: &BTreeSet<String>,
) -> Result<(), String> {
    let _shared = namespace::reserve_shared(&namespace::global(home))?;
    let paths = match manifests(&home.join("prepared"), false) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!(
                "SKIP prepared cache collection in {}: {error}",
                home.display()
            );
            return Ok(());
        }
    };
    for path in paths {
        let stem = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let obsolete = if let Some(target) = stem.strip_prefix("target-") {
            !targets.contains(target)
        } else if stem.starts_with("set-") {
            match read::<ArtifactReferences>(&path) {
                Ok(artifact) => artifact
                    .programs
                    .iter()
                    .filter_map(|program| program.target.as_ref())
                    .any(|target| !targets.contains(target)),
                Err(error) => {
                    eprintln!("SKIP prepared cache {}: {error}", path.display());
                    false
                }
            }
        } else {
            false
        };
        if obsolete && let Err(error) = fs::remove_file(&path) {
            eprintln!("SKIP obsolete prepared cache {}: {error}", path.display());
        }
    }
    Ok(())
}

struct Namespace {
    directory: PathBuf,
    active: bool,
    stale: bool,
    skipped: bool,
    _reservation: Option<FileLock>,
}

#[derive(Default)]
struct Reachable {
    artifacts: BTreeSet<PathBuf>,
    runs: BTreeSet<OsString>,
    objects: BTreeSet<OsString>,
}

impl Reachable {
    fn artifact(
        &mut self,
        containers: &[PathBuf],
        artifact: &ArtifactReferences,
    ) -> Result<(), String> {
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

    fn run(&mut self, containers: &[PathBuf], run: &RunReferences) -> Result<(), String> {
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
    let (mut namespaces, mut unknown_references) = namespaces(&global, home);
    let mut containers = vec![global.join("baseline-inputs")];
    containers.extend(
        namespaces
            .iter()
            .map(|scope| scope.directory.join("artifacts")),
    );
    let mut reachable = Reachable::default();
    let mut unknown_baselines = false;
    let baseline_paths = match manifests(&global.join("baselines"), true) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("SKIP baseline collection in {}: {error}", global.display());
            unknown_baselines = true;
            Vec::new()
        }
    };
    for path in baseline_paths {
        if let Err(error) = read::<BaselineReferences>(&path)
            .and_then(|baseline| reachable.run(&containers, &baseline.run))
        {
            eprintln!("SKIP baseline {}: {error}", path.display());
            unknown_baselines = true;
        }
    }
    if unknown_baselines {
        unknown_references = true;
        for scope in &mut namespaces {
            skip(scope, "a baseline's references are unreadable");
        }
    }
    for scope in &mut namespaces {
        if scope.skipped {
            continue;
        }
        let result = if scope.active {
            entries(&scope.directory.join("artifacts")).map(|entries| {
                reachable
                    .artifacts
                    .extend(entries.into_iter().map(|entry| entry.path()));
            })
        } else if !scope.stale {
            roots(&scope.directory, &containers, &mut reachable)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            skip(scope, &error);
            unknown_references = true;
        }
    }
    for artifact in reachable.artifacts.clone() {
        if let Err(error) = collect_objects(&artifact, &mut reachable.objects) {
            if let Some(scope) = namespaces
                .iter_mut()
                .find(|scope| artifact.starts_with(&scope.directory))
            {
                skip(scope, &error);
                unknown_references = true;
            } else {
                eprintln!("SKIP retained input {}: {error}", artifact.display());
                unknown_references = true;
            }
        }
    }
    for mut scope in namespaces {
        if scope.active || scope.skipped {
            continue;
        }
        if scope.stale {
            if reachable
                .artifacts
                .iter()
                .any(|path| path.starts_with(&scope.directory))
            {
                let reason = format!(
                    "cannot prune stale namespace {}: a live baseline still references its inputs",
                    scope.directory.display()
                );
                skip(&mut scope, &reason);
                unknown_references = true;
                continue;
            }
            let directory = scope.directory.clone();
            drop(scope);
            if let Err(error) = fs::remove_dir_all(&directory) {
                eprintln!(
                    "SKIP benchmark namespace {}: prune stale namespace: {error}",
                    directory.display()
                );
                unknown_references = true;
            }
        } else if let Err(error) = sweep_namespace(&scope.directory, &reachable) {
            skip(&mut scope, &error);
            unknown_references = true;
        }
    }
    if unknown_references {
        eprintln!(
            "SKIP shared benchmark input collection in {}: stored references are unreadable",
            global.display()
        );
    } else {
        for result in [
            sweep_paths(&global.join("baseline-inputs"), &reachable.artifacts),
            sweep(&global.join("objects"), &reachable.objects),
        ] {
            if let Err(error) = result {
                eprintln!("SKIP shared input collection: {error}");
            }
        }
    }
    Ok(())
}

fn skip(scope: &mut Namespace, error: &str) {
    eprintln!(
        "SKIP benchmark namespace {}: {error}",
        scope.directory.display()
    );
    scope.skipped = true;
}

fn namespaces(global: &Path, current: &Path) -> (Vec<Namespace>, bool) {
    let mut scopes = Vec::new();
    let mut unknown_references = false;
    let entries = match entries(&global.join("namespaces")) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("SKIP benchmark namespaces in {}: {error}", global.display());
            return (scopes, true);
        }
    };
    for entry in entries {
        let directory = entry.path();
        let mut scope = Namespace {
            directory,
            active: false,
            stale: false,
            skipped: false,
            _reservation: None,
        };
        let inspect = || -> Result<(Option<FileLock>, bool, bool), String> {
            let kind = entry.file_type().map_err(|error| {
                format!("inspect namespace {}: {error}", scope.directory.display())
            })?;
            if !kind.is_dir() || kind.is_symlink() {
                return Err("benchmark namespace is not a real directory".into());
            }
            let reservation = if scope.directory == current {
                None
            } else {
                namespace::try_reserve(&scope.directory)?
            };
            let active = scope.directory != current && reservation.is_none();
            let stale =
                scope.directory != current && !active && missing_worktree(&scope.directory)?;
            Ok((reservation, active, stale))
        };
        match inspect() {
            Ok((reservation, active, stale)) => {
                scope._reservation = reservation;
                scope.active = active;
                scope.stale = stale;
            }
            Err(error) => {
                skip(&mut scope, &error);
                unknown_references = true;
            }
        }
        scopes.push(scope);
    }
    (scopes, unknown_references)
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
        reachable.artifact(containers, &read::<ArtifactReferences>(&path)?)?;
    }
    for path in manifests(&home.join("runs"), false)? {
        reachable.run(containers, &read::<RunReferences>(&path)?)?;
    }
    Ok(())
}

fn collect_objects(artifact: &Path, objects: &mut BTreeSet<OsString>) -> Result<(), String> {
    match fs::symlink_metadata(artifact) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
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
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("inspect {}: {error}", inventory.display())),
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
            return Err(format!(
                "benchmark object inventory is not a real file: {}",
                inventory.display()
            ));
        }
        Ok(_) => {}
    }
    let inventory_objects: BTreeMap<String, String> = read(&inventory)?;
    for object in inventory_objects.values() {
        if object.len() != 64 || !object.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!(
                "invalid object identity {object:?} in {}",
                inventory.display()
            ));
        }
        objects.insert(object.into());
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
