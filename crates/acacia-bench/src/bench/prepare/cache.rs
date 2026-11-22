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
        .map_err(|error| {
            format!(
                "serialize prepared input key for targets {}: {error}",
                selection
                    .targets
                    .iter()
                    .map(|target| target.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?,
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
    let directory = prepared.artifact.directory.clone();
    println!("REUSE {}", directory.display());
    Ok(Some(prepared.artifact))
}

pub(in crate::bench) fn verify_artifact(home: &Path, artifact: &Artifact) -> Result<(), String> {
    verified_files(home, artifact)
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", artifact_context(artifact)))
}

fn verified_files(home: &Path, artifact: &Artifact) -> Result<BTreeMap<String, String>, String> {
    if !valid_identity(&artifact.id) {
        return Err(format!(
            "invalid retained artifact identity {:?}",
            artifact.id
        ));
    }
    let directory = artifact.directory.clone();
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
        let object = storage::namespace::global(home).join("objects").join(id);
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
            && !program
                .environment
                .contains_key("ACACIA_BENCH_PREPARATION_FAILED")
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
    store_inner(home, path, key, artifact)
        .map_err(|error| format!("{}: {error}", artifact_context(artifact)))
}

fn store_inner(home: &Path, path: &Path, key: String, artifact: &Artifact) -> Result<(), String> {
    if !valid_identity(&artifact.id) {
        return Err(format!(
            "invalid prepared artifact identity {:?}",
            artifact.id
        ));
    }
    let directory = artifact.directory.clone();
    let files = inventory(&directory)?;
    let _shared = storage::namespace::reserve_shared(&storage::namespace::global(home))?;
    let objects = storage::namespace::global(home).join("objects");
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
            fs::copy(&input, &temporary).map_err(|error| {
                format!(
                    "retain prepared content {} at {}: {error}",
                    input.display(),
                    temporary.display()
                )
            })?;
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
        fs::hard_link(&object, &temporary).map_err(|error| {
            format!(
                "share prepared object {} as {} for input {}: {error}",
                object.display(),
                temporary.display(),
                input.display()
            )
        })?;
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

pub(in crate::bench) fn pin_at(artifact: &mut Artifact, destination: &Path) -> Result<(), String> {
    if artifact.directory == destination {
        return Ok(());
    }
    pin_snapshot(&artifact.directory, destination)
        .map_err(|error| format!("{}: {error}", artifact_context(artifact)))?;
    artifact.programs = artifact
        .programs
        .iter()
        .map(|program| program.relocate(&artifact.directory, destination))
        .collect();
    artifact.directory = destination.into();
    Ok(())
}

fn pin_snapshot(source: &Path, destination: &Path) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            return matching_snapshot(source, destination);
        }
        Ok(_) => {
            return Err(format!(
                "pinned snapshot is not a real directory: {}",
                destination.display()
            ));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "inspect pinned snapshot {}: {error}",
                destination.display()
            ));
        }
    }
    let parent = destination
        .parent()
        .ok_or_else(|| format!("pinned snapshot has no parent: {}", destination.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create snapshot directory {}: {error}", parent.display()))?;
    let temporary = parent.join(format!("snapshot-{}.tmp", storage::identity()));
    let result = link_tree(source, &temporary)
        .and_then(|()| matching_snapshot(source, &temporary))
        .and_then(|()| {
            fs::rename(&temporary, destination).map_err(|error| {
                format!(
                    "publish pinned snapshot {} as {}: {error}",
                    temporary.display(),
                    destination.display()
                )
            })
        });
    if let Err(error) = result {
        match fs::remove_dir_all(&temporary) {
            Ok(()) => {}
            Err(cleanup) if cleanup.kind() == ErrorKind::NotFound => {}
            Err(cleanup) => {
                return Err(format!(
                    "{error}; remove incomplete snapshot {}: {cleanup}",
                    temporary.display()
                ));
            }
        }
        return Err(error);
    }
    Ok(())
}

fn matching_snapshot(source: &Path, destination: &Path) -> Result<(), String> {
    let expected = inventory(source)?;
    let actual = inventory(destination)?;
    if expected != actual {
        let difference = expected
            .keys()
            .chain(actual.keys())
            .find(|relative| expected.get(*relative) != actual.get(*relative));
        return Err(format!(
            "pinned snapshot {} differs from source {} at {difference:?}",
            destination.display(),
            source.display()
        ));
    }
    for name in ["objects.json", "links.json"] {
        if optional_file(&source.join(name))? != optional_file(&destination.join(name))? {
            return Err(format!(
                "pinned snapshot {} inventory {name} differs from source {}",
                destination.display(),
                source.display()
            ));
        }
    }
    Ok(())
}

fn optional_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "read snapshot inventory {}: {error}",
            path.display()
        )),
    }
}

fn link_tree(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("pin {}: {error}", destination.display()))?;
    for entry in fs::read_dir(source)
        .map_err(|error| format!("read pinned inputs {}: {error}", source.display()))?
    {
        let entry =
            entry.map_err(|error| format!("read pinned input {}: {error}", source.display()))?;
        let path = entry.path();
        let output = destination.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|error| format!("inspect {}: {error}", path.display()))?;
        if kind.is_dir() {
            link_tree(&path, &output)?;
        } else if kind.is_file() {
            fs::hard_link(&path, &output).map_err(|error| {
                format!("pin {} as {}: {error}", path.display(), output.display())
            })?;
        } else if kind.is_symlink() {
            let link = fs::read_link(&path)
                .map_err(|error| format!("read link {}: {error}", path.display()))?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, &output)
                .map_err(|error| format!("pin link {}: {error}", output.display()))?;
            #[cfg(windows)]
            if path.is_dir() {
                std::os::windows::fs::symlink_dir(link, &output)
            } else {
                std::os::windows::fs::symlink_file(link, &output)
            }
            .map_err(|error| format!("pin link {}: {error}", output.display()))?;
        } else {
            return Err(format!("unsupported pinned input {}", path.display()));
        }
    }
    Ok(())
}

fn replace(source: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(windows)]
    if destination.is_file() {
        fs::remove_file(destination)
            .map_err(|error| format!("replace {}: {error}", destination.display()))?;
    }
    fs::rename(source, destination).map_err(|error| {
        format!(
            "publish prepared input {} as {}: {error}",
            source.display(),
            destination.display()
        )
    })?;
    // POSIX rename leaves both names when they already link the same inode.
    match fs::remove_file(source) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "remove shared input staging link {}: {error}",
            source.display()
        )),
    }
}

pub(in crate::bench) fn source_identity(root: &Path, source: &Path) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ])
        .arg(source)
        .output()
        .map_err(|error| {
            format!(
                "inventory command source {}: git: {error}",
                source.display()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "inventory command source {}: git failed: {}",
            source.display(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut files = BTreeMap::new();
    for name in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
    {
        let name = std::str::from_utf8(name)
            .map_err(|error| format!("source {} filename: {error}", source.display()))?;
        let path = root.join(name);
        if path.is_file() {
            files.insert(name, object_id(&path)?);
        }
    }
    Ok(hash(&serde_json::to_vec(&files).map_err(|error| {
        format!("hash source {}: {error}", source.display())
    })?))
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
        let entry = entry
            .map_err(|error| format!("read inventory entry in {}: {error}", directory.display()))?;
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
            .map_err(|error| {
                format!(
                    "locate prepared input {} within {}: {error}",
                    path.display(),
                    root.display()
                )
            })?
            .to_str()
            .ok_or_else(|| format!("prepared input path is not UTF-8: {}", path.display()))?;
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
            let canonical_root = root.canonicalize().map_err(|error| {
                format!("resolve prepared input root {}: {error}", root.display())
            })?;
            if !resolved.starts_with(canonical_root) {
                return Err(format!(
                    "prepared symlink {} escapes its artifact",
                    path.display()
                ));
            }
            format!(
                "symlink:{}",
                target.to_str().ok_or_else(|| format!(
                    "prepared symlink {} target is not UTF-8: {}",
                    path.display(),
                    target.display()
                ))?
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
                .map_err(|error| {
                    format!(
                        "read prepared content permissions {}: {error}",
                        path.display()
                    )
                })?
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

fn artifact_context(artifact: &Artifact) -> String {
    let targets = artifact
        .programs
        .iter()
        .map(|program| program.target.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "targets [{targets}], artifact {} at {}",
        artifact.id,
        artifact.directory.display()
    )
}

#[cfg(test)]
#[path = "../../tests/bench/prepare/cache.rs"]
mod tests;
