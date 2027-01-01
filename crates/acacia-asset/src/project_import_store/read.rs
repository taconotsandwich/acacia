use alloc::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord, ManifestOutput, Sha256Digest, hash::hash_reader,
    hash_bytes,
};

use super::ProjectImportStore;
use super::checked_documents::CheckedDocuments;
use super::layout::{
    GENERATION_FILE, GENERATIONS_DIR, HEAD_FILE, LOCK_FILE, MANIFESTS_DIR, OBJECTS_DIR, REGISTRY_FILE, SHA256_DIR,
    STAGING_DIR, StoreLayout, WRITE_FENCE_MARKER_FILE, is_ignorable_os_metadata, object_path, optional_metadata,
    require_directory, require_file,
};
use super::schema::{GenerationFile, HeadFile};
use super::secure_fs::{FileAccess, open_confined_regular_file};

pub(super) fn load_current(layout: &StoreLayout) -> Result<ProjectImportStore, AssetRegistryError> {
    let (current, head) = resolve_current(layout)?;
    match head {
        Some(head) => load_generation(&current, &head.generation_sha256),
        None => Ok(fresh(layout)),
    }
}

pub(super) fn load_exact(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<ProjectImportStore, AssetRegistryError> {
    let (current, _) = resolve_current(layout)?;
    if optional_metadata(&current.root)?.is_none() {
        return Err(AssetRegistryError::Import(format!(
            "project import store {} does not exist",
            current.root.display()
        )));
    }
    load_generation(&current, generation_sha256)
}

/// The tree holding the current state, and the HEAD selecting its generation.
///
/// The live store answers as soon as it has a HEAD. Until then -- a fresh
/// clone, or a project never imported on this machine -- the tracked baseline
/// is what the project is at, and a generation is addressed inside whichever
/// tree that turns out to be. Only an absent live HEAD hands over: a live store
/// that exists and is malformed fails here rather than letting a stale baseline
/// stand in for it.
fn resolve_current(layout: &StoreLayout) -> Result<(StoreLayout, Option<HeadFile>), AssetRegistryError> {
    if let Some(head) = load_head(layout)? {
        return Ok((layout.clone(), Some(head)));
    }
    let baseline = layout.baseline();
    match load_head(&baseline)? {
        Some(head) => Ok((baseline, Some(head))),
        None => Ok((layout.clone(), None)),
    }
}

/// Whether the tracked baseline is what makes `generation_sha256` current.
pub(super) fn baseline_selects(
    layout: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<bool, AssetRegistryError> {
    Ok(load_head(&layout.baseline())?.is_some_and(|head| &head.generation_sha256 == generation_sha256))
}

/// The HEAD a store root selects, or `None` when the root or its HEAD is absent.
pub(super) fn load_head(layout: &StoreLayout) -> Result<Option<HeadFile>, AssetRegistryError> {
    match optional_metadata(&layout.root)? {
        None => return Ok(None),
        Some(metadata) if metadata.file_type().is_dir() => {}
        Some(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import store {} is not a regular directory",
                layout.root.display()
            )));
        }
    }
    let head = read_head(layout)?;
    validate_root_entries(layout)?;
    Ok(head)
}

pub(super) fn read_head(layout: &StoreLayout) -> Result<Option<HeadFile>, AssetRegistryError> {
    let head_path = layout.head();
    if optional_metadata(&head_path)?.is_none() {
        return Ok(None);
    }
    let mut source = String::new();
    open_confined_regular_file(
        &layout.project_root,
        &head_path,
        "project import HEAD",
        FileAccess::Read,
    )?
    .read_to_string(&mut source)?;
    Ok(Some(HeadFile::parse(&source, &layout.root)?))
}

static REGISTRIES: CheckedDocuments<AssetRegistry> = CheckedDocuments::new();
static MANIFESTS: CheckedDocuments<ImportManifest> = CheckedDocuments::new();

/// Load a generation and check all of it. What its documents say is taken
/// from an earlier load when their text still hashes the same; the objects
/// they name are looked at every time.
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
    let registry = REGISTRIES.value(&descriptor.registry_sha256, &registry_source, canonical_registry)?;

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
        let manifest = MANIFESTS.value(&entry.manifest_sha256, &source, |source| {
            canonical_manifest(source, &entry.target_key)
        })?;
        if manifest.target() != &entry.target || manifest.target().cache_key() != entry.target_key {
            return Err(AssetRegistryError::Import(format!(
                "manifest target '{}' does not match filename and generation descriptor",
                entry.target_key
            )));
        }
        for record in manifest.all_records() {
            for output in &record.outputs {
                validate_object_reference(&layout.live_root, &output.object_sha256)?;
            }
        }
        for compiled in manifest.compiled_outputs() {
            if let Some(digest) = compiled.state.object_sha256() {
                validate_object_reference(&layout.live_root, digest)?;
            }
        }
        if let Some(library) = manifest.shader_library() {
            validate_object_reference(&layout.live_root, &library.object_sha256)?;
        }
        manifests.insert(entry.target_key, manifest);
    }

    Ok(ProjectImportStore::from_parts(
        layout.root.clone(),
        layout.live_root.clone(),
        Some(generation_sha256.clone()),
        registry,
        manifests,
    ))
}

fn canonical_registry(source: &str) -> Result<AssetRegistry, AssetRegistryError> {
    let registry = AssetRegistry::from_toml(source)?;
    if registry.to_toml()? != source {
        return Err(AssetRegistryError::Import(
            "project import registry is not canonical".to_owned(),
        ));
    }
    Ok(registry)
}

fn canonical_manifest(source: &str, target_key: &str) -> Result<ImportManifest, AssetRegistryError> {
    let manifest = ImportManifest::from_toml(source)?;
    if manifest.to_toml()? != source {
        return Err(AssetRegistryError::Import(format!(
            "manifest for target '{target_key}' is not canonical"
        )));
    }
    Ok(manifest)
}

/// The hash of an object of the store, from its path and the file open there.
pub(super) type HashObject = dyn Fn(&Path, &File) -> io::Result<Sha256Digest> + Send + Sync;

/// Hashes every byte of the object.
pub(super) fn hash_whole_object(_path: &Path, file: &File) -> io::Result<Sha256Digest> {
    hash_reader(file)
}

pub(super) fn validated_object_path(
    root: &Path,
    object_sha256: &Sha256Digest,
    hash: &HashObject,
) -> Result<PathBuf, AssetRegistryError> {
    let path = validate_object_reference(root, object_sha256)?;
    let file = open_confined_regular_file(root, &path, "project import object", FileAccess::Read)?;
    if &hash(&path, &file)? != object_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "object {} does not match its SHA-256 digest",
            path.display()
        )));
    }
    Ok(path)
}

fn output_is_valid(root: &Path, output: &ManifestOutput, hash: &HashObject) -> Result<bool, AssetRegistryError> {
    let path = validate_object_reference(root, &output.object_sha256)?;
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
    Ok(hash(&path, &file)? == output.object_sha256)
}

pub(super) fn record_outputs_are_valid(
    root: &Path,
    record: &ImportRecord,
    hash: &HashObject,
) -> Result<bool, AssetRegistryError> {
    if record.outputs.is_empty() {
        return Ok(false);
    }
    let mut valid = true;
    for output in &record.outputs {
        if !output_is_valid(root, output, hash)? {
            valid = false;
        }
    }
    Ok(valid)
}

pub(super) fn validate_object_reference(
    root: &Path,
    object_sha256: &Sha256Digest,
) -> Result<PathBuf, AssetRegistryError> {
    let path = object_path(root, object_sha256);
    validate_existing_components(root, &path)?;
    Ok(path)
}

pub(super) fn read_object_bytes(root: &Path, object_sha256: &Sha256Digest) -> Result<Vec<u8>, AssetRegistryError> {
    let path = validate_object_reference(root, object_sha256)?;
    let mut file = open_confined_regular_file(root, &path, "project import object", FileAccess::Read)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if &hash_bytes(&bytes) != object_sha256 {
        return Err(AssetRegistryError::Import(format!(
            "object {} does not match its SHA-256 digest",
            path.display()
        )));
    }
    Ok(bytes)
}

/// An empty store rooted at the live tree, which is where its first write lands.
fn fresh(layout: &StoreLayout) -> ProjectImportStore {
    ProjectImportStore::from_parts(
        layout.live_root.clone(),
        layout.live_root.clone(),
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
        if is_ignorable_os_metadata(&entry)? {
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
