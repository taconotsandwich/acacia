use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::{
    hash::hash_reader, hash_bytes, AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget,
    ManifestOutput,
};
use acacia_core::AssetId;

use super::layout::{
    canonical_relative_path, optional_metadata, require_directory, require_file, StoreLayout,
    ARTIFACTS_DIR, GENERATIONS_DIR, GENERATION_FILE, HEAD_FILE, LOCK_FILE, MANIFESTS_DIR,
    REGISTRY_FILE, STAGING_DIR,
};
use super::schema::{validate_sha256, GenerationFile, HeadFile};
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

pub(super) fn load_generation(
    layout: &StoreLayout,
    generation_sha256: &str,
) -> Result<ProjectImportStore, AssetRegistryError> {
    validate_sha256("generation", generation_sha256)?;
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
    if hash_bytes(descriptor_source.as_bytes()) != generation_sha256 {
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
                validate_output_reference(&layout.root, manifest.target(), output)?;
            }
        }
        manifests.insert(entry.target_key, manifest);
    }

    Ok(ProjectImportStore::from_parts(
        layout.root.clone(),
        Some(generation_sha256.to_owned()),
        registry,
        manifests,
    ))
}

pub(super) fn validated_output_path(
    root: &Path,
    target: &ImportTarget,
    output: &ManifestOutput,
) -> Result<PathBuf, AssetRegistryError> {
    let path = validate_output_reference(root, target, output)?;
    let file = open_confined_regular_file(root, &path, "project import artifact")?;
    if hash_reader(file)? != output.output_hash {
        return Err(AssetRegistryError::Import(format!(
            "artifact {} does not match manifest hash",
            path.display()
        )));
    }
    Ok(path)
}

pub(super) fn output_is_valid(
    root: &Path,
    target: &ImportTarget,
    output: &ManifestOutput,
) -> Result<bool, AssetRegistryError> {
    let path = validate_output_reference(root, target, output)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import artifact {} is not a regular file",
                path.display()
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    let file = open_confined_regular_file(root, &path, "project import artifact")?;
    Ok(hash_reader(file)? == output.output_hash)
}

pub(super) fn validate_output_reference(
    root: &Path,
    target: &ImportTarget,
    output: &ManifestOutput,
) -> Result<PathBuf, AssetRegistryError> {
    let relative = canonical_relative_path(&output.output_path)?;
    let expected_prefix = Path::new(ARTIFACTS_DIR).join(target.cache_key());
    if !relative.starts_with(&expected_prefix) {
        return Err(AssetRegistryError::Import(format!(
            "artifact path '{}' is outside target '{}'",
            output.output_path,
            target.cache_key()
        )));
    }
    let remainder = relative.strip_prefix(&expected_prefix).map_err(|_| {
        AssetRegistryError::Import(format!(
            "artifact path '{}' has no target-relative transaction",
            output.output_path
        ))
    })?;
    let mut components = remainder.components();
    let transaction = components
        .next()
        .and_then(|component| component.as_os_str().to_str())
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "artifact path '{}' has no canonical transaction identifier",
                output.output_path
            ))
        })?;
    let transaction_id = AssetId::from_str(transaction).map_err(|_| {
        AssetRegistryError::Import(format!(
            "artifact path '{}' has invalid transaction identifier '{transaction}'",
            output.output_path
        ))
    })?;
    let savepoint = components
        .next()
        .and_then(|component| component.as_os_str().to_str())
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "artifact path '{}' has no canonical savepoint identifier",
                output.output_path
            ))
        })?;
    let savepoint_id = AssetId::from_str(savepoint).map_err(|_| {
        AssetRegistryError::Import(format!(
            "artifact path '{}' has invalid savepoint identifier '{savepoint}'",
            output.output_path
        ))
    })?;
    if transaction_id.to_string() != transaction
        || savepoint_id.to_string() != savepoint
        || components.next().is_none()
    {
        return Err(AssetRegistryError::Import(format!(
            "artifact path '{}' must contain canonical transaction/savepoint identifiers and an artifact tail",
            output.output_path
        )));
    }
    let path = root.join(relative);
    validate_existing_components(root, &path)?;
    Ok(path)
}

pub(super) fn read_output_bytes(
    root: &Path,
    target: &ImportTarget,
    output: &ManifestOutput,
) -> Result<Vec<u8>, AssetRegistryError> {
    let path = validate_output_reference(root, target, output)?;
    let mut file = open_confined_regular_file(root, &path, "project import artifact")?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if hash_bytes(&bytes) != output.output_hash {
        return Err(AssetRegistryError::Import(format!(
            "artifact {} does not match manifest hash",
            path.display()
        )));
    }
    Ok(bytes)
}

fn fresh(layout: &StoreLayout) -> ProjectImportStore {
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
        OsString::from(GENERATIONS_DIR),
        OsString::from(ARTIFACTS_DIR),
        OsString::from(STAGING_DIR),
    ]);
    for entry in std::fs::read_dir(&layout.root)? {
        let entry = entry?;
        if !allowed.contains(&entry.file_name()) {
            return Err(AssetRegistryError::Import(format!(
                "unknown project import store entry {}",
                entry.path().display()
            )));
        }
    }
    for (path, name) in [
        (layout.generations(), "project import generations"),
        (layout.artifacts(), "project import artifacts"),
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
            "artifact {} escapes project import store {}",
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
                    "artifact path component {} is not regular",
                    current.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
