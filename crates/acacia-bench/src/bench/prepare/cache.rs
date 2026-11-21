use super::super::{
    registry::BenchmarkSelection,
    storage::{self, Artifact},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
pub(super) struct Prepared {
    pub key: String,
    pub files: BTreeMap<String, String>,
    #[serde(flatten)]
    pub artifact: Artifact,
}

pub(super) fn path(home: &Path, name: &str) -> PathBuf {
    home.join("prepared").join(format!("{name}.json"))
}

pub(super) fn key(
    source: &str,
    selection: &BenchmarkSelection,
    fingerprint: &BTreeMap<String, String>,
    availability: &BTreeMap<String, Option<String>>,
) -> Result<String, String> {
    Ok(hash(
        &serde_json::to_vec(&(
            source,
            &selection.targets,
            &selection.fixtures,
            fingerprint,
            availability,
        ))
        .map_err(|error| error.to_string())?,
    ))
}

pub(super) fn read(home: &Path, path: &Path, key: &str) -> Result<Option<Artifact>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let prepared: Prepared = match storage::read(path) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };
    if prepared.key != key || !valid_identity(&prepared.artifact.id) {
        return Ok(None);
    }
    let files = match verified_files(home, &prepared.artifact) {
        Ok(files) => files,
        Err(_) => return Ok(None),
    };
    if files != prepared.files {
        return Ok(None);
    }
    let directory = home.join("artifacts").join(&prepared.artifact.id);
    println!("REUSE {}", directory.display());
    Ok(Some(prepared.artifact))
}

pub(in crate::bench) fn verify_artifact(home: &Path, artifact: &Artifact) -> Result<(), String> {
    verified_files(home, artifact).map(|_| ())
}

fn verified_files(home: &Path, artifact: &Artifact) -> Result<BTreeMap<String, String>, String> {
    if !valid_identity(&artifact.id) {
        return Err(format!(
            "invalid retained artifact identity {:?}",
            artifact.id
        ));
    }
    let directory = home.join("artifacts").join(&artifact.id);
    let metadata = fs::symlink_metadata(&directory).map_err(|error| {
        format!(
            "retained artifact {} is missing: {error}",
            directory.display()
        )
    })?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "retained artifact is not a real directory: {}",
            directory.display()
        ));
    }
    let objects = read_inventory(&directory, "objects.json")?;
    let links = read_inventory(&directory, "links.json")?;
    let mut expected = objects.clone();
    for (relative, target) in &links {
        if expected
            .insert(relative.clone(), format!("symlink:{target}"))
            .is_some()
        {
            return Err(format!(
                "retained artifact {} input {relative:?} has conflicting kinds",
                artifact.id
            ));
        }
    }
    let actual = inventory(&directory)?;
    for relative in expected.keys().chain(actual.keys()) {
        if expected.get(relative) != actual.get(relative) {
            return Err(format!(
                "retained artifact {} input {relative:?} changed: expected={:?}, current={:?}",
                artifact.id,
                expected.get(relative),
                actual.get(relative)
            ));
        }
    }
    for id in objects.values() {
        if !valid_object(id) {
            return Err(format!(
                "retained artifact {} has invalid content object {id:?}",
                artifact.id
            ));
        }
        let object = home.join("objects").join(id);
        let metadata = fs::symlink_metadata(&object).map_err(|error| {
            format!(
                "retained artifact {} object {} is missing: {error}",
                artifact.id,
                object.display()
            )
        })?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(format!(
                "retained artifact {} object is not a real file: {}",
                artifact.id,
                object.display()
            ));
        }
        if object_id(&object)? != *id {
            return Err(format!(
                "retained artifact {} content object {id} changed",
                artifact.id
            ));
        }
    }
    for program in &artifact.programs {
        if !program.environment.contains_key("ACACIA_BENCH_UNAVAILABLE")
            && (!program.executable.is_file() || !program.working_directory.is_dir())
        {
            return Err(format!(
                "retained artifact {} program {} or its working directory is missing: {}",
                artifact.id,
                program.target,
                program.executable.display()
            ));
        }
    }
    Ok(actual)
}

fn read_inventory(directory: &Path, name: &str) -> Result<BTreeMap<String, String>, String> {
    let manifest = directory.join(name);
    let metadata = fs::symlink_metadata(&manifest).map_err(|error| {
        format!(
            "retained artifact inventory {} is missing: {error}",
            manifest.display()
        )
    })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(format!(
            "retained artifact inventory is not a real file: {}",
            manifest.display()
        ));
    }
    storage::read(&manifest)
}

pub(super) fn store(
    home: &Path,
    path: &Path,
    key: String,
    artifact: &Artifact,
) -> Result<(), String> {
    if !valid_identity(&artifact.id) {
        return Err(format!(
            "invalid prepared artifact identity {:?}",
            artifact.id
        ));
    }
    let directory = home.join("artifacts").join(&artifact.id);
    let files = inventory(&directory)?;
    let objects = home.join("objects");
    fs::create_dir_all(&objects)
        .map_err(|error| format!("create object directory {}: {error}", objects.display()))?;
    let mut regular = BTreeMap::new();
    let mut links = BTreeMap::new();
    for (relative, id) in &files {
        if let Some(target) = id.strip_prefix("symlink:") {
            links.insert(relative.clone(), target.to_owned());
            continue;
        }
        regular.insert(relative.clone(), id.clone());
        let input = directory.join(relative);
        let object = objects.join(id);
        let valid = match fs::symlink_metadata(&object) {
            Ok(metadata) if metadata.is_file() => object_id(&object)? == *id,
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "prepared content object must not be a symlink: {}",
                    object.display()
                ));
            }
            Ok(_) => {
                return Err(format!(
                    "content object is not a file: {}",
                    object.display()
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => return Err(format!("inspect {}: {error}", object.display())),
        };
        if !valid {
            let temporary = objects.join(format!("{}.tmp", storage::identity()));
            fs::copy(&input, &temporary)
                .map_err(|error| format!("retain prepared content {}: {error}", input.display()))?;
            if object_id(&temporary)? != *id {
                let _ = fs::remove_file(&temporary);
                return Err(format!(
                    "prepared input changed while retaining {}",
                    input.display()
                ));
            }
            replace(&temporary, &object)?;
        }
        let temporary = input.with_extension(format!("{}.link", storage::identity()));
        fs::hard_link(&object, &temporary)
            .map_err(|error| format!("share prepared input {}: {error}", input.display()))?;
        replace(&temporary, &input)?;
    }
    storage::write(&directory.join("objects.json"), &regular)?;
    storage::write(&directory.join("links.json"), &links)?;
    storage::write(
        path,
        &Prepared {
            key,
            files,
            artifact: artifact.clone(),
        },
    )
}

fn replace(source: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(windows)]
    if destination.is_file() {
        fs::remove_file(destination)
            .map_err(|error| format!("replace {}: {error}", destination.display()))?;
    }
    fs::rename(source, destination)
        .map_err(|error| format!("publish prepared input {}: {error}", destination.display()))
}

fn inventory(directory: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    visit(directory, directory, &mut files)?;
    Ok(files)
}

fn visit(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("inventory {}: {error}", directory.display()))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", path.display()))?;
        if path == root.join("objects.json") || path == root.join("links.json") {
            continue;
        }
        if kind.is_dir() {
            visit(root, &path, files)?;
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|error| error.to_string())?
            .to_str()
            .ok_or("prepared path is not UTF-8")?;
        if Path::new(relative)
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!("invalid prepared input path {relative:?}"));
        }
        let value = if kind.is_symlink() {
            let target = fs::read_link(&path)
                .map_err(|error| format!("read prepared symlink {}: {error}", path.display()))?;
            if target.is_absolute()
                || target
                    .components()
                    .any(|component| matches!(component, Component::Prefix(_) | Component::RootDir))
            {
                return Err(format!(
                    "prepared symlink {} must have a relative target",
                    path.display()
                ));
            }
            let resolved = path
                .canonicalize()
                .map_err(|error| format!("resolve prepared symlink {}: {error}", path.display()))?;
            let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
            if !resolved.starts_with(canonical_root) {
                return Err(format!(
                    "prepared symlink {} escapes its artifact",
                    path.display()
                ));
            }
            format!(
                "symlink:{}",
                target
                    .to_str()
                    .ok_or("prepared symlink target is not UTF-8")?
            )
        } else if kind.is_file() {
            object_id(&path)?
        } else {
            return Err(format!(
                "unsupported prepared input kind: {}",
                path.display()
            ));
        };
        files.insert(relative.into(), value);
    }
    Ok(())
}

fn valid_identity(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_object(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn object_id(path: &Path) -> Result<String, String> {
    let mut bytes = fs::read(path).map_err(|error| format!("hash {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        bytes.extend(
            fs::metadata(path)
                .map_err(|error| error.to_string())?
                .permissions()
                .mode()
                .to_le_bytes(),
        );
    }
    Ok(hash(&bytes))
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "../../tests/bench/prepare/cache.rs"]
mod tests;
