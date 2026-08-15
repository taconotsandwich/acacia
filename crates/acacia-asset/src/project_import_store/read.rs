use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::{
    hash::hash_reader, hash_bytes, AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord,
    ManifestOutput, Sha256Digest,
};

use super::layout::{
    object_path, optional_metadata, require_directory, require_file, StoreLayout, GENERATIONS_DIR,
    GENERATION_FILE, HEAD_FILE, IGNORABLE_OS_METADATA_FILES, LOCK_FILE, MANIFESTS_DIR, OBJECTS_DIR,
    REGISTRY_FILE, SHA256_DIR, STAGING_DIR, WRITE_FENCE_MARKER_FILE,
};
use super::schema::{GenerationFile, HeadFile};
use super::secure_fs::open_confined_regular_file;
use super::ProjectImportStore;

pub(super) fn load_current(layout: &StoreLayout) -> Result<ProjectImportStore, AssetRegistryError> {
    match optional_metadata(&layout.root)? {
        None => return Ok(fresh(layout)),
        Some(metadata) if metadata.file_type().is_dir() => {}
        Some(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} is not a regular directory",
                layout.root.display()
            )))
        }
    }
    validate_root_entries(layout)?;

    let head_path = layout.head();
    match std::fs::symlink_metadata(&head_path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import HEAD {} is not a regular file",
                head_path.display()
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(fresh(layout));
        }
        Err(error) => return Err(error.into()),
    }

    let head_source = std::fs::read_to_string(&head_path)?;
    let head = HeadFile::parse(&head_source)?;
    load_generation(layout, &head.generation_sha256)
}

pub(super) fn load_exact(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<ProjectImportStore, AssetRegistryError> {
    match optional_metadata(&layout.root)? {
        Some(metadata) if metadata.file_type().is_dir() => {}
        Some(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} is not a regular directory",
                layout.root.display()
            )))
        }
        None => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} does not exist",
                layout.root.display()
            )))
        }
    }
    validate_root_entries(layout)?;
    load_generation(layout, generation_sha256)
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
    let expected_refs = expected_files
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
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
        for record in manifest.all_records() {
            for output in &record.outputs {
                validate_output_reference(&layout.root, output)?;
            }
        }
        manifests.insert(entry.target_key, manifest);
    }

    Ok(ProjectImportStore::from_parts(
        layout.root.clone(),
        Some(generation_sha256.clone()),
        registry,
        manifests,
    ))
}

pub(super) fn validated_output_path(
    root: &Path,
    output: &ManifestOutput,
) -> Result<PathBuf, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    let file = open_confined_regular_file(root, &path, "project import object")?;
    if hash_reader(file)? != output.object_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "object {} does not match its SHA-256 digest",
            path.display()
        )));
    }
    Ok(path)
}

pub(super) fn output_is_valid(
    root: &Path,
    output: &ManifestOutput,
) -> Result<bool, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import object {} is not a regular file",
                path.display()
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    let file = open_confined_regular_file(root, &path, "project import object")?;
    if hash_reader(file)? != output.object_sha256 {
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn record_outputs_are_valid(
    root: &Path,
    record: &ImportRecord,
) -> Result<bool, AssetRegistryError> {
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

pub(super) fn validate_output_reference(
    root: &Path,
    output: &ManifestOutput,
) -> Result<PathBuf, AssetRegistryError> {
    let path = object_path(root, &output.object_sha256);
    validate_existing_components(root, &path)?;
    Ok(path)
}

pub(super) fn read_output_bytes(
    root: &Path,
    output: &ManifestOutput,
) -> Result<Vec<u8>, AssetRegistryError> {
    let path = validate_output_reference(root, output)?;
    let mut file = open_confined_regular_file(root, &path, "project import object")?;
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

pub(super) fn fresh(layout: &StoreLayout) -> ProjectImportStore {
    ProjectImportStore::from_parts(
        layout.root.clone(),
        None,
        AssetRegistry::new(),
        BTreeMap::new(),
    )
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
        let is_ignorable_metadata = IGNORABLE_OS_METADATA_FILES
            .iter()
            .any(|name| file_name == OsStr::new(*name))
            && entry.file_type()?.is_file();
        if is_ignorable_metadata {
            continue;
        }
        return Err(AssetRegistryError::Import(format!(
            "unknown project import store entry {}",
            entry.path().display()
        )));
    }
    for (path, name) in [
        (layout.generations(), "project import generations"),
        (layout.objects(), "project import objects"),
        (layout.staging(), "project import staging"),
    ] {
        if let Some(metadata) = optional_metadata(&path)? {
            if !metadata.file_type().is_dir() {
                return Err(AssetRegistryError::Import(format!(
                    "{name} {} is not a regular directory",
                    path.display()
                )));
            }
        }
    }
    validate_objects_entries(layout)?;
    let lock = layout.lock();
    if let Some(metadata) = optional_metadata(&lock)? {
        if !metadata.file_type().is_file() {
            return Err(AssetRegistryError::Import(format!(
                "project import writer lock {} is not a regular file",
                lock.display()
            )));
        }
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

fn require_exact_entries(
    directory: &Path,
    expected: &[&str],
    name: &str,
) -> Result<(), AssetRegistryError> {
    let expected = expected
        .iter()
        .map(|value| OsString::from(*value))
        .collect::<BTreeSet<_>>();
    let actual = std::fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<BTreeSet<_>, _>>()?;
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
    require_directory(&current, "project import store")?;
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
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
