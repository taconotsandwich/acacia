use alloc::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord, ManifestOutput, Sha256Digest, hash::hash_reader,
    hash_bytes,
};

use super::ProjectImportStore;
use super::layout::{
    GENERATION_FILE, GENERATIONS_DIR, HEAD_FILE, LOCK_FILE, MANIFESTS_DIR, OBJECTS_DIR, REGISTRY_FILE, SHA256_DIR,
    STAGING_DIR, StoreLayout, WRITE_FENCE_MARKER_FILE, is_ignorable_os_metadata, object_path, optional_metadata,
    require_directory, require_file, validate_optional_directory,
};
use super::schema::{GenerationFile, HeadFile};
use super::secure_fs::{FileAccess, open_confined_regular_file};

pub(super) enum Head {
    Missing,
    Stale,
    Current(HeadFile),
}

pub(super) fn load_current(layout: &StoreLayout) -> Result<ProjectImportStore, AssetRegistryError> {
    load_selected(layout, load_head(layout)?)
}

pub(super) fn load_selected(layout: &StoreLayout, live_head: Head) -> Result<ProjectImportStore, AssetRegistryError> {
    let (current, head) = resolve_current(layout, live_head)?;
    match head {
        Some(head) => load_generation(&current, &head.generation_sha256),
        None => Ok(fresh(&current)),
    }
}

pub(super) fn load_exact(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<ProjectImportStore, AssetRegistryError> {
    let (current, head) = resolve_current(layout, load_head(layout)?)?;
    if head.is_none() && current.live_objects_stale {
        return Err(AssetRegistryError::Import(format!(
            "project import store {} has no usable generation",
            current.root.display()
        )));
    }
    if optional_metadata(&current.root)?.is_none() {
        return Err(AssetRegistryError::Import(format!(
            "project import store {} does not exist",
            current.root.display()
        )));
    }
    load_generation(&current, generation_sha256)
}

/// The live HEAD takes precedence. A missing or foreign HEAD hands over to
/// the tracked baseline. A corrupt HEAD or generation of the current format
/// fails so a baseline cannot mask damage to the live store.
fn resolve_current(
    layout: &StoreLayout,
    live_head: Head,
) -> Result<(StoreLayout, Option<HeadFile>), AssetRegistryError> {
    if let Head::Current(head) = live_head {
        return Ok((layout.clone(), Some(head)));
    }
    let mut live = layout.clone();
    live.live_objects_stale = matches!(live_head, Head::Stale);
    let baseline = live.baseline();
    match load_head(&baseline)? {
        Head::Current(head) => Ok((baseline, Some(head))),
        Head::Missing | Head::Stale => Ok((live, None)),
    }
}

/// Whether the tracked baseline is what makes `generation_sha256` current.
pub(super) fn baseline_selects(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<bool, AssetRegistryError> {
    Ok(matches!(
        load_head(&layout.baseline())?,
        Head::Current(head) if &head.generation_sha256 == generation_sha256
    ))
}

pub(super) fn load_head(layout: &StoreLayout) -> Result<Head, AssetRegistryError> {
    match optional_metadata(&layout.root)? {
        None => return Ok(Head::Missing),
        Some(metadata) if metadata.file_type().is_dir() => {}
        Some(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} is not a regular directory",
                layout.root.display()
            )));
        }
    }

    let head_path = layout.head();
    let head = if optional_metadata(&head_path)?.is_some() {
        let mut source = String::new();
        open_confined_regular_file(
            &layout.project_root,
            &head_path,
            "project import HEAD",
            FileAccess::Read,
        )?
        .read_to_string(&mut source)?;
        match HeadFile::parse(&source)? {
            Some(head) => Head::Current(head),
            None => return Ok(Head::Stale),
        }
    } else {
        Head::Missing
    };

    validate_root_entries(layout)?;
    Ok(head)
}

pub(super) fn load_generation(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<ProjectImportStore, AssetRegistryError> {
    let generation_dir = layout.generation(generation_sha256);
    require_directory(&layout.generations(), "project import generations")?;
    require_directory(&generation_dir, "project import generation")?;
    require_exact_entries(
        &generation_dir,
        &[GENERATION_FILE, REGISTRY_FILE, MANIFESTS_DIR],
        "project import generation",
    )?;

    let descriptor_path = generation_dir.join(GENERATION_FILE);
    require_file(&descriptor_path, "project import generation descriptor")?;
    let descriptor_source = std::fs::read_to_string(&descriptor_path)?;
    if &hash_bytes(descriptor_source.as_bytes()) != generation_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "generation descriptor hash does not match directory '{generation_sha256}'"
        )));
    }
    let descriptor = GenerationFile::parse(&descriptor_source)?;

    let registry_path = generation_dir.join(REGISTRY_FILE);
    require_file(&registry_path, "project import registry")?;
    let registry_source = std::fs::read_to_string(&registry_path)?;
    if hash_bytes(registry_source.as_bytes()) != descriptor.registry_sha256 {
        return Err(AssetRegistryError::Import(
            "project import registry hash does not match generation descriptor".to_owned(),
        ));
    }
    let registry = AssetRegistry::from_toml(&registry_source)?;
    if registry.to_toml()? != registry_source {
        return Err(AssetRegistryError::Import(
            "project import registry is not canonical".to_owned(),
        ));
    }

    let manifest_dir = generation_dir.join(MANIFESTS_DIR);
    require_directory(&manifest_dir, "project import manifests")?;
    let expected_files = descriptor
        .manifests
        .iter()
        .map(|entry| format!("{}.toml", entry.target_key))
        .collect::<Vec<_>>();
    let expected_refs = expected_files.iter().map(String::as_str).collect::<Vec<_>>();
    require_exact_entries(&manifest_dir, &expected_refs, "project import manifests")?;

    let mut manifests = BTreeMap::new();
    for entry in descriptor.manifests {
        let manifest_path = manifest_dir.join(format!("{}.toml", entry.target_key));
        require_file(&manifest_path, "project import target manifest")?;
        let source = std::fs::read_to_string(&manifest_path)?;
        if hash_bytes(source.as_bytes()) != entry.manifest_sha256 {
            return Err(AssetRegistryError::Import(format!(
                "manifest hash for target '{}' does not match generation descriptor",
                entry.target_key
            )));
        }
        let manifest = ImportManifest::from_toml(&source)?;
        if manifest.to_toml()? != source {
            return Err(AssetRegistryError::Import(format!(
                "manifest for target '{}' is not canonical",
                entry.target_key
            )));
        }
        if manifest.target() != &entry.target || manifest.target().cache_key() != entry.target_key {
            return Err(AssetRegistryError::Import(format!(
                "manifest target '{}' does not match filename and generation descriptor",
                entry.target_key
            )));
        }
        if !layout.live_objects_stale {
            for record in manifest.all_records() {
                for output in &record.outputs {
                    validate_output_reference(&layout.live_root, output)?;
                }
            }
        }
        manifests.insert(entry.target_key, manifest);
    }

    Ok(ProjectImportStore::from_parts(
        layout,
        Some(generation_sha256.clone()),
        registry,
        manifests,
    ))
}

pub(super) fn validated_output_path(root: &Path, output: &ManifestOutput) -> Result<PathBuf, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    let file = open_confined_regular_file(root, &path, "project import object", FileAccess::Read)?;
    if hash_reader(file)? != output.object_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "object {} does not match its SHA-256 digest",
            path.display()
        )));
    }
    Ok(path)
}

pub(super) fn output_is_valid(root: &Path, output: &ManifestOutput) -> Result<bool, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import object {} is not a regular file",
                path.display()
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    let file = open_confined_regular_file(root, &path, "project import object", FileAccess::Read)?;
    Ok(hash_reader(file)? == output.object_sha256)
}

pub(super) fn record_outputs_are_valid(root: &Path, record: &ImportRecord) -> Result<bool, AssetRegistryError> {
    if record.outputs.is_empty() {
        return Ok(false);
    }
    let mut valid = true;
    for output in &record.outputs {
        if !output_is_valid(root, output)? {
            valid = false;
        }
    }
    Ok(valid)
}

pub(super) fn validate_output_reference(root: &Path, output: &ManifestOutput) -> Result<PathBuf, AssetRegistryError> {
    let path = object_path(root, &output.object_sha256);
    validate_existing_components(root, &path)?;
    Ok(path)
}

pub(super) fn read_output_bytes(root: &Path, output: &ManifestOutput) -> Result<Vec<u8>, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    let mut file = open_confined_regular_file(root, &path, "project import object", FileAccess::Read)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if hash_bytes(&bytes) != output.object_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "object {} does not match its SHA-256 digest",
            path.display()
        )));
    }
    Ok(bytes)
}

/// An empty store rooted at the live tree, which is where its first write lands.
fn fresh(layout: &StoreLayout) -> ProjectImportStore {
    ProjectImportStore::from_parts(layout, None, AssetRegistry::new(), BTreeMap::new())
}

fn validate_root_entries(layout: &StoreLayout) -> Result<(), AssetRegistryError> {
    let allowed = BTreeSet::from([
        OsString::from(HEAD_FILE),
        OsString::from(LOCK_FILE),
        OsString::from(WRITE_FENCE_MARKER_FILE),
        OsString::from(GENERATIONS_DIR),
        OsString::from(OBJECTS_DIR),
        OsString::from(STAGING_DIR),
    ]);
    for entry in std::fs::read_dir(&layout.root)? {
        let entry = entry?;
        let file_name = entry.file_name();
        if allowed.contains(&file_name) {
            continue;
        }
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        return Err(AssetRegistryError::Import(format!(
            "unknown project import store entry {}",
            entry.path().display()
        )));
    }
    validate_optional_directory(&layout.generations(), "project import generations")?;
    if layout.live_objects_stale {
        return Ok(());
    }
    for (path, name) in [
        (layout.objects(), "project import objects"),
        (layout.staging(), "project import staging"),
    ] {
        if let Some(metadata) = optional_metadata(&path)?
            && !metadata.file_type().is_dir()
        {
            return Err(AssetRegistryError::Import(format!(
                "{name} {} is not a regular directory",
                path.display()
            )));
        }
    }
    validate_objects_entries(layout)?;
    let lock = layout.lock();
    if let Some(metadata) = optional_metadata(&lock)?
        && !metadata.file_type().is_file()
    {
        return Err(AssetRegistryError::Import(format!(
            "project import writer lock {} is not a regular file",
            lock.display()
        )));
    }
    Ok(())
}

fn validate_objects_entries(layout: &StoreLayout) -> Result<(), AssetRegistryError> {
    let objects = layout.objects();
    if optional_metadata(&objects)?.is_none() {
        return Ok(());
    }
    for entry in std::fs::read_dir(&objects)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        if entry.file_name() != SHA256_DIR {
            return Err(AssetRegistryError::Import(format!(
                "unknown project import object algorithm entry {}",
                entry.path().display()
            )));
        }
        let metadata = std::fs::symlink_metadata(entry.path())?;
        if !metadata.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project import SHA-256 objects {} is not a regular directory",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn require_exact_entries(directory: &Path, expected: &[&str], name: &str) -> Result<(), AssetRegistryError> {
    let expected = expected
        .iter()
        .map(|value| OsString::from(*value))
        .collect::<BTreeSet<_>>();
    let mut actual = BTreeSet::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        actual.insert(entry.file_name());
    }
    if actual != expected {
        return Err(AssetRegistryError::Import(format!(
            "{name} {} has unexpected or missing entries",
            directory.display()
        )));
    }
    Ok(())
}

fn validate_existing_components(root: &Path, path: &Path) -> Result<(), AssetRegistryError> {
    let relative = path.strip_prefix(root).map_err(|_| {
        AssetRegistryError::Import(format!(
            "object {} escapes project import store {}",
            path.display(),
            root.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    // The machine-local store need not exist yet: a project opened from its
    // tracked baseline has every record and not one of the objects they name.
    // That is the same answer an absent object gives -- the record is stale and
    // the import pipeline rebuilds it -- so it is not a malformed store.
    match optional_metadata(&current)? {
        None => return Ok(()),
        Some(metadata) if metadata.file_type().is_dir() => {}
        Some(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} is not a regular directory",
                current.display()
            )));
        }
    }
    let component_count = relative.components().count();
    for (index, component) in relative.components().enumerate() {
        current.push(component.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if index + 1 == component_count && metadata.file_type().is_file() => {}
            Ok(metadata) if index + 1 < component_count && metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "object path component {} is not regular",
                    current.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
