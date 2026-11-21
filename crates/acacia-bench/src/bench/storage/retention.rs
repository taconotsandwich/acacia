use super::{Artifact, Baseline, Run, read};
use acacia_file_lock::FileLock;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

/// Hold across preparation, execution and publication so collection cannot
/// remove another benchmark process's unpublished inputs.
pub(in crate::bench) fn reserve(home: &Path) -> Result<FileLock, String> {
    fs::create_dir_all(home).map_err(|error| error.to_string())?;
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("storage.lock"))
        .map_err(|error| format!("open benchmark storage reservation: {error}"))?;
    FileLock::lock(file).map_err(|error| format!("reserve benchmark storage: {error}"))
}

#[derive(Default)]
struct Reachable {
    artifacts: BTreeSet<OsString>,
    runs: BTreeSet<OsString>,
    objects: BTreeSet<OsString>,
}

impl Reachable {
    fn artifact(&mut self, home: &Path, artifact: &Artifact) -> Result<(), String> {
        self.artifacts.insert(identity(&artifact.id)?);
        for program in &artifact.programs {
            for path in [&program.executable, &program.working_directory] {
                if let Ok(relative) = path.strip_prefix(home.join("artifacts"))
                    && let Some(Component::Normal(name)) = relative.components().next()
                {
                    self.artifacts.insert(name.to_owned());
                }
                if let Ok(relative) = path.strip_prefix(home.join("objects"))
                    && let Some(Component::Normal(name)) = relative.components().next()
                {
                    self.objects.insert(name.to_owned());
                }
            }
        }
        Ok(())
    }

    fn run(&mut self, home: &Path, run: &Run) -> Result<(), String> {
        self.runs.insert(identity(&run.id)?);
        self.artifact(home, &run.artifact)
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

/// Retain current preparations, the latest result for each selection, and
/// every named baseline. Baseline reason history does not own old binaries.
/// The caller holds the storage reservation for its entire operation.
pub(in crate::bench) fn prune(home: &Path) -> Result<(), String> {
    let mut reachable = Reachable::default();
    for path in manifests(&home.join("prepared"), false)? {
        reachable.artifact(home, &read::<Artifact>(&path)?)?;
    }
    for path in manifests(&home.join("runs"), false)? {
        reachable.run(home, &read::<Run>(&path)?)?;
    }
    for path in manifests(&home.join("baselines"), true)? {
        reachable.run(home, &read::<Baseline>(&path)?.run)?;
    }
    for artifact in &reachable.artifacts {
        let inventory = home.join("artifacts").join(artifact).join("objects.json");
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
    sweep(&home.join("artifacts"), &reachable.artifacts, false)?;
    sweep(&home.join("preflight"), &reachable.artifacts, false)?;
    sweep(&home.join("raw"), &reachable.runs, false)?;
    sweep(&home.join("history"), &reachable.runs, true)?;
    sweep(&home.join("workspaces"), &BTreeSet::new(), false)?;
    sweep(&home.join("objects"), &reachable.objects, false)?;
    Ok(())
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

fn sweep(directory: &Path, keep: &BTreeSet<OsString>, json: bool) -> Result<(), String> {
    for entry in entries(directory)? {
        let path = entry.path();
        let retained = if json {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && path.file_stem().is_some_and(|name| keep.contains(name))
        } else {
            keep.contains(&entry.file_name())
        };
        if retained {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", path.display()))?;
        if kind.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        }
        .map_err(|error| format!("prune benchmark storage {}: {error}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/bench/storage/retention.rs"]
mod tests;
