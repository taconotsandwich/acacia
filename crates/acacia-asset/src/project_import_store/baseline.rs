use std::io::Read;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{AssetRegistryError, Sha256Digest};

use super::ProjectImportStore;
use super::layout::{
    GENERATION_FILE, MANIFESTS_DIR, REGISTRY_FILE, StoreLayout, create_confined_directory,
    is_ignorable_os_metadata, optional_metadata, sync_directory,
};
use super::read::{load_generation, load_head};
use super::schema::HeadFile;
use super::secure_fs::{FileAccess, open_confined_regular_file};
use super::transaction::write_exclusive;

/// What a publish left in the tracked baseline.
#[derive(Debug, Clone)]
pub struct PublishedBaseline {
    generation_sha256: Sha256Digest,
    baseline_root: PathBuf,
}

impl PublishedBaseline {
    pub fn generation_sha256(&self) -> &Sha256Digest {
        &self.generation_sha256
    }

    pub fn baseline_root(&self) -> &Path {
        &self.baseline_root
    }
}

/// Copy the generation the live HEAD names into the tracked baseline.
///
/// The baseline is the asset-id map plus the manifests describing it, so a
/// publish takes the generation directory and the HEAD selecting it and
/// nothing else: objects, staging, the writer lock and the write fence are
/// rebuildable per machine and stay behind.
///
/// The three steps run in the only order an interruption cannot damage. The
/// generation lands first, while the baseline HEAD still names the generation
/// it named before -- one the publish never touches. The HEAD moves second, by
/// a rename, so it names either the old generation or the new one and both are
/// present at that instant. Superseded generations go last, once no HEAD can
/// reach them. A publish stopped anywhere in between leaves at worst a
/// generation nothing points at, never a HEAD pointing at nothing.
pub(super) fn publish(layout: &StoreLayout) -> Result<PublishedBaseline, AssetRegistryError> {
    let Some(head) = load_head(layout)? else {
        return Err(AssetRegistryError::Import(format!(
            "project import store {} has no generation to publish",
            layout.live_root.display()
        )));
    };
    let generation_sha256 = head.generation_sha256;
    let live = load_generation(layout, &generation_sha256)?;
    let baseline = layout.baseline();
    let staging = Staging::create(layout)?;

    let staged_generation = staging.root.join(generation_sha256.as_str());
    stage_generation(layout, &live, &generation_sha256, &staged_generation)?;
    install_generation(layout, &baseline, &generation_sha256, &staged_generation)?;
    install_head(&baseline, &generation_sha256, &staging.root)?;
    drop(staging);
    remove_superseded_generations(&baseline, &generation_sha256)?;

    Ok(PublishedBaseline {
        generation_sha256,
        baseline_root: baseline.root,
    })
}

/// Copy the generation into the live store's staging area.
///
/// `load_generation` has already proved the source holds exactly a descriptor,
/// a registry and one manifest per target, so the copy names those files rather
/// than walking the directory: nothing outside that set can be picked up.
fn stage_generation(
    layout: &StoreLayout,
    live: &ProjectImportStore,
    generation_sha256: &Sha256Digest,
    staged: &Path,
) -> Result<(), AssetRegistryError> {
    let source = layout.generation(generation_sha256);
    let staged_manifests = staged.join(MANIFESTS_DIR);
    create_confined_directory(&layout.project_root, &staged_manifests)?;
    for file in [GENERATION_FILE, REGISTRY_FILE] {
        copy_confined_file(&layout.project_root, &source.join(file), &staged.join(file))?;
    }
    for target_key in live.manifests.keys() {
        let file = format!("{target_key}.toml");
        copy_confined_file(
            &layout.project_root,
            &source.join(MANIFESTS_DIR).join(&file),
            &staged_manifests.join(&file),
        )?;
    }
    sync_directory(&staged_manifests)?;
    sync_directory(staged)
}

fn copy_confined_file(
    project_root: &Path,
    source: &Path,
    destination: &Path,
) -> Result<(), AssetRegistryError> {
    let mut file = open_confined_regular_file(
        project_root,
        source,
        "project import generation file",
        FileAccess::Read,
    )?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    write_exclusive(destination, &bytes)
}

/// Move the staged generation into the baseline and re-validate it there.
///
/// The rename is what makes the generation appear whole, so a publish killed
/// mid-copy leaves its debris in the machine-local staging area instead of a
/// half-written directory in the tracked tree.
fn install_generation(
    layout: &StoreLayout,
    baseline: &StoreLayout,
    generation_sha256: &Sha256Digest,
    staged: &Path,
) -> Result<(), AssetRegistryError> {
    create_confined_directory(&layout.project_root, &baseline.generations())?;
    let destination = baseline.generation(generation_sha256);
    if optional_metadata(&destination)?.is_none() {
        std::fs::rename(staged, &destination)?;
        sync_directory(&baseline.generations())?;
    }
    load_generation(baseline, generation_sha256)?;
    Ok(())
}

fn install_head(
    baseline: &StoreLayout,
    generation_sha256: &Sha256Digest,
    staging_root: &Path,
) -> Result<(), AssetRegistryError> {
    let destination = baseline.head();
    match std::fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import baseline HEAD {} is not a regular file",
                destination.display()
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let head = HeadFile::new(generation_sha256.clone());
    let staged_head = staging_root.join(format!("HEAD-{}", AssetId::new()));
    write_exclusive(&staged_head, &head.canonical_bytes()?)?;
    crate::durable_fs::replace(&staged_head, &destination)?;
    sync_directory(&baseline.root)
}

/// Leave the baseline holding exactly the generation its HEAD names.
///
/// Without this the tracked tree would grow by one generation per publish, and
/// a checkout would carry every asset-id map the project ever had.
fn remove_superseded_generations(
    baseline: &StoreLayout,
    generation_sha256: &Sha256Digest,
) -> Result<(), AssetRegistryError> {
    let generations = baseline.generations();
    let mut superseded = Vec::new();
    for entry in std::fs::read_dir(&generations)? {
        let entry = entry?;
        if is_ignorable_os_metadata(&entry)? {
            continue;
        }
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_str().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "project import baseline generation entry {} does not have a canonical UTF-8 name",
                path.display()
            ))
        })?;
        let digest = Sha256Digest::parse(name).map_err(|error| {
            AssetRegistryError::Import(format!(
                "project import baseline generation entry {} is invalid: {error}",
                path.display()
            ))
        })?;
        if &digest == generation_sha256 {
            continue;
        }
        if !std::fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project import baseline generation {} is not a regular directory",
                path.display()
            )));
        }
        superseded.push(path);
    }
    if superseded.is_empty() {
        return Ok(());
    }
    for path in superseded {
        std::fs::remove_dir_all(path)?;
    }
    sync_directory(&generations)
}

/// A scratch directory inside the live store.
///
/// Staging in the machine-local tree keeps every partial file a publish writes
/// out of the tracked one, and keeps the scratch directory itself out of a
/// `git status`.
struct Staging {
    staging: PathBuf,
    root: PathBuf,
}

impl Staging {
    fn create(layout: &StoreLayout) -> Result<Self, AssetRegistryError> {
        let staging = layout.staging();
        let root = staging.join(AssetId::new().to_string());
        create_confined_directory(&layout.project_root, &root)?;
        Ok(Self { staging, root })
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir(&self.staging);
    }
}
