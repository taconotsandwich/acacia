use alloc::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::{AssetRegistryError, ImportManifest, Sha256Digest};

use super::ProjectImportStore;
use super::layout::{
    SHA256_DIR, StoreLayout, is_ignorable_os_metadata, optional_metadata, require_confined_directory, require_file,
    sync_directory,
};
use super::read::load_generation;

/// The objects a loaded generation of the live store names.
pub(super) struct GenerationObjects {
    generation_sha256: Sha256Digest,
    objects: BTreeSet<Sha256Digest>,
}

impl GenerationObjects {
    /// `None` for a store without a generation or read from the tracked
    /// baseline, whose copy in the live store was not read.
    pub(super) fn of(store: &ProjectImportStore) -> Option<Self> {
        if store.is_baseline() {
            return None;
        }
        Some(Self {
            generation_sha256: store.generation_sha256.clone()?,
            objects: referenced_objects(&store.manifests),
        })
    }
}

/// `loaded` is a generation the caller's transaction has loaded, which its
/// writer lock keeps as it was.
pub(super) fn collect_unreferenced_objects(
    layout: &StoreLayout,
    loaded: Option<&GenerationObjects>,
) -> Result<usize, AssetRegistryError> {
    let referenced = collect_referenced_objects(layout, loaded)?;
    let ObjectInventory { prefixes, objects } = collect_object_inventory(layout)?;
    let unreferenced = objects
        .into_iter()
        .filter(|object| !referenced.contains(&object.digest))
        .collect::<Vec<_>>();
    delete_objects(layout, &unreferenced, &prefixes)
}

struct ObjectInventory {
    prefixes: BTreeSet<PathBuf>,
    objects: Vec<StoredObject>,
}

impl ObjectInventory {
    fn empty() -> Self {
        Self {
            prefixes: BTreeSet::new(),
            objects: Vec::new(),
        }
    }
}

struct StoredObject {
    digest: Sha256Digest,
    path: PathBuf,
}

fn referenced_objects(manifests: &BTreeMap<String, ImportManifest>) -> BTreeSet<Sha256Digest> {
    let mut referenced = BTreeSet::new();
    for manifest in manifests.values() {
        for record in manifest.all_records() {
            referenced.extend(record.outputs.iter().map(|output| output.object_sha256.clone()));
        }
        for compiled in manifest.compiled_outputs() {
            if let Some(digest) = compiled.state.object_sha256() {
                referenced.insert(digest.clone());
            }
        }
        if let Some(library) = manifest.shader_library() {
            referenced.insert(library.object_sha256.clone());
        }
    }
    referenced
}

fn collect_referenced_objects(
    layout: &StoreLayout,
    loaded: Option<&GenerationObjects>,
) -> Result<BTreeSet<Sha256Digest>, AssetRegistryError> {
    let generations = layout.generations();
    let Some(metadata) = optional_metadata(&generations)? else {
        return Ok(BTreeSet::new());
    };
    if !metadata.file_type().is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "project import generations {} is not a regular directory",
            generations.display()
        )));
    }

    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&generations)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        entries.push(entry);
    }
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut referenced = BTreeSet::new();
    for entry in entries {
        let path = entry.path();
        let file_name = entry.file_name();
        let name = canonical_name(&file_name, "project import generation", &path)?;
        let digest = Sha256Digest::parse(name).map_err(|error| {
            AssetRegistryError::Import(format!(
                "project import generation entry {} is invalid: {error}",
                path.display()
            ))
        })?;
        if !std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project import generation {} is not a regular directory",
                path.display()
            )));
        }
        match loaded {
            Some(loaded) if loaded.generation_sha256 == digest => referenced.extend(loaded.objects.iter().cloned()),
            _ => referenced.extend(referenced_objects(&load_generation(layout, &digest)?.manifests)),
        }
    }
    Ok(referenced)
}

fn collect_object_inventory(layout: &StoreLayout) -> Result<ObjectInventory, AssetRegistryError> {
    let objects = layout.objects();
    let Some(metadata) = optional_metadata(&objects)? else {
        return Ok(ObjectInventory::empty());
    };
    if !metadata.file_type().is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "project import objects {} is not a regular directory",
            objects.display()
        )));
    }

    let mut algorithm_entries = Vec::new();
    for entry in std::fs::read_dir(&objects)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        algorithm_entries.push(entry);
    }
    algorithm_entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in &algorithm_entries {
        let path = entry.path();
        if entry.file_name() != OsStr::new(SHA256_DIR) {
            return Err(AssetRegistryError::Import(format!(
                "unknown project import object algorithm entry {}",
                path.display()
            )));
        }
        if !std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project import SHA-256 objects {} is not a regular directory",
                path.display()
            )));
        }
    }
    if algorithm_entries.is_empty() {
        return Ok(ObjectInventory::empty());
    }
    collect_sha256_inventory(&layout.sha256_objects())
}

fn collect_sha256_inventory(sha256: &Path) -> Result<ObjectInventory, AssetRegistryError> {
    let mut prefixes = Vec::new();
    for entry in std::fs::read_dir(sha256)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        prefixes.push(entry);
    }
    prefixes.sort_by_key(std::fs::DirEntry::file_name);
    let mut inventory = ObjectInventory::empty();
    for prefix in prefixes {
        let path = prefix.path();
        let file_name = prefix.file_name();
        let name = canonical_name(&file_name, "project import object prefix", &path)?;
        if !is_sha256_prefix(name) {
            return Err(AssetRegistryError::Import(format!(
                "project import object prefix {} is not canonical lowercase hexadecimal",
                path.display()
            )));
        }
        if !std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project import object prefix {} is not a regular directory",
                path.display()
            )));
        }
        inventory.objects.extend(collect_prefix_inventory(&path, name)?);
        inventory.prefixes.insert(path);
    }
    Ok(inventory)
}

fn collect_prefix_inventory(prefix_path: &Path, prefix: &str) -> Result<Vec<StoredObject>, AssetRegistryError> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(prefix_path)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        entries.push(entry);
    }
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut objects = Vec::with_capacity(entries.len());
    for entry in entries {
        let path = entry.path();
        let file_name = entry.file_name();
        let name = canonical_name(&file_name, "project import object", &path)?;
        let digest = Sha256Digest::parse(name).map_err(|error| {
            AssetRegistryError::Import(format!(
                "project import object entry {} is invalid: {error}",
                path.display()
            ))
        })?;
        if !digest.as_str().starts_with(prefix) {
            return Err(AssetRegistryError::Import(format!(
                "project import object {} is stored under the wrong digest prefix",
                path.display()
            )));
        }
        if !std::fs::symlink_metadata(&path)?.file_type().is_file() {
            return Err(AssetRegistryError::Import(format!(
                "project import object {} is not a regular file",
                path.display()
            )));
        }
        objects.push(StoredObject { digest, path });
    }
    Ok(objects)
}

fn delete_objects(
    layout: &StoreLayout,
    objects: &[StoredObject],
    prefixes: &BTreeSet<PathBuf>,
) -> Result<usize, AssetRegistryError> {
    let mut deleted = 0;
    let mut deletion_error = None;
    for object in objects {
        if let Err(error) = revalidate_object_path(layout, object) {
            deletion_error = Some(error);
            break;
        }
        if let Err(error) = std::fs::remove_file(&object.path) {
            deletion_error = Some(error.into());
            break;
        }
        deleted += 1;
    }

    let sync_result = sync_object_directories(layout, prefixes);
    if let Some(error) = deletion_error {
        sync_result?;
        return Err(error);
    }
    sync_result?;
    Ok(deleted)
}

fn revalidate_object_path(layout: &StoreLayout, object: &StoredObject) -> Result<(), AssetRegistryError> {
    let expected = layout.object(&object.digest);
    if object.path != expected {
        return Err(AssetRegistryError::Import(format!(
            "project import object {} is not in its canonical digest path",
            object.path.display()
        )));
    }
    let prefix = object.path.parent().expect("canonical object path has a digest prefix");
    require_confined_directory(&layout.project_root, prefix)?;
    require_file(&object.path, "project import object")
}

fn sync_object_directories(layout: &StoreLayout, prefixes: &BTreeSet<PathBuf>) -> Result<(), AssetRegistryError> {
    if prefixes.is_empty() {
        return Ok(());
    }
    for prefix in prefixes {
        sync_directory(prefix)?;
    }
    sync_directory(&layout.sha256_objects())?;
    sync_directory(&layout.objects())?;
    sync_directory(&layout.live_root)
}

fn canonical_name<'a>(name: &'a OsStr, kind: &str, path: &Path) -> Result<&'a str, AssetRegistryError> {
    name.to_str().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "{kind} entry {} does not have a canonical UTF-8 name",
            path.display()
        ))
    })
}

fn is_sha256_prefix(value: &str) -> bool {
    value.len() == 2
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
