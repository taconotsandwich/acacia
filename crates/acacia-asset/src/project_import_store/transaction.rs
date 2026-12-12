use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use acacia_core::AssetId;
use sha2::{Digest, Sha256};

use crate::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget, ImporterCatalog, Sha256Digest, hash::hash_reader,
    hash_bytes,
};

use super::ProjectImportStore;
use super::fence::{ExclusiveFenceInner, ProjectImportFenceGuard};
use super::layout::{
    GENERATION_FILE, HEAD_FILE, LOCK_FILE, MANIFESTS_DIR, REGISTRY_FILE, StoreLayout, WRITE_FENCE_MARKER_FILE,
    create_confined_directory, optional_metadata, require_confined_directory, sync_directory,
};
use super::read::{
    Head, baseline_selects, load_current, load_exact, load_generation, load_head, load_selected,
    validate_output_reference, validated_output_path,
};
use super::schema::{GenerationFile, GenerationManifest, HeadFile};
use super::secure_fs::{
    FileAccess, hash_confined_regular_file, open_confined_regular_file, validate_relative_components,
};

#[path = "transaction/commit.rs"]
mod commit;
#[cfg(test)]
#[path = "../tests/project_import_store/transaction/durability_tests/mod.rs"]
mod durability_tests;
mod rebase;
#[cfg(test)]
#[path = "../tests/project_import_store/transaction/rebase_tests/mod.rs"]
mod rebase_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/transaction/recovery_tests/mod.rs"]
mod recovery_tests;

pub struct ProjectImportWrite {
    layout: StoreLayout,
    transaction_id: String,
    base_generation_sha256: Option<Sha256Digest>,
    published_generation_sha256: Option<Sha256Digest>,
    staging_root: PathBuf,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
    written_targets: BTreeSet<String>,
    object_publication_started: AtomicBool,
    #[cfg(test)]
    commit_fault: core::sync::atomic::AtomicU8,
    _write_fence: ProjectImportFenceGuard,
}

#[cfg(test)]
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectImportCommitFault {
    AfterGenerationPublication = 1,
    AfterHeadReplacement = 2,
    PublishedGenerationRemoval = 3,
}

pub struct ProjectImportSavepoint {
    layout: StoreLayout,
    staging_root: PathBuf,
    transaction_id: String,
    id: String,
    root: PathBuf,
    output_dir: PathBuf,
}

pub struct ProjectImportPreparedSavepoint {
    savepoint: ProjectImportSavepoint,
    objects: Vec<PreparedObject>,
}

pub struct ProjectImportPreparedOutput {
    object_sha256: Sha256Digest,
}

pub struct ProjectImportCommitLease {
    write: ProjectImportWrite,
}

pub struct ProjectImportCommitFailure {
    error: AssetRegistryError,
    lease: Box<ProjectImportCommitLease>,
}

impl ProjectImportCommitLease {
    pub fn restore_head_for_recovery_retaining_lease(
        self,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<(ProjectImportStore, Self), ProjectImportCommitFailure> {
        match self.write.restore_head_for_recovery_inner(generation_sha256) {
            Ok(store) => Ok((store, self)),
            Err(error) => Err(ProjectImportCommitFailure {
                error,
                lease: Box::new(self),
            }),
        }
    }

    pub fn restore_head_for_recovery(
        self,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        match self.restore_head_for_recovery_retaining_lease(generation_sha256) {
            Ok((store, _lease)) => Ok(store),
            Err(failure) => {
                let (error, _lease) = failure.into_error_and_lease();
                Err(error)
            }
        }
    }

    pub fn rollback_published_generation_retaining_lease(
        mut self,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<(ProjectImportStore, Self), ProjectImportCommitFailure> {
        let store = match self.write.restore_head_for_recovery_inner(generation_sha256) {
            Ok(store) => store,
            Err(error) => {
                return Err(ProjectImportCommitFailure {
                    error,
                    lease: Box::new(self),
                });
            }
        };
        match self.write.remove_published_generation_after_rollback() {
            Ok(()) => Ok((store, self)),
            Err(error) => Err(ProjectImportCommitFailure {
                error,
                lease: Box::new(self),
            }),
        }
    }

    pub fn rollback_published_generation(
        self,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        match self.rollback_published_generation_retaining_lease(generation_sha256) {
            Ok((store, _lease)) => Ok(store),
            Err(failure) => {
                let (error, _lease) = failure.into_error_and_lease();
                Err(error)
            }
        }
    }
}

impl ProjectImportCommitFailure {
    pub fn from_error_and_lease(error: AssetRegistryError, lease: ProjectImportCommitLease) -> Self {
        Self {
            error,
            lease: Box::new(lease),
        }
    }

    pub fn into_error_and_lease(self) -> (AssetRegistryError, ProjectImportCommitLease) {
        (self.error, *self.lease)
    }
}

struct PreparedObject {
    source: PathBuf,
    output: ProjectImportPreparedOutput,
}

struct ProjectImportGenerationPlan {
    registry_source: String,
    manifest_sources: Vec<(String, String)>,
    descriptor: GenerationFile,
    generation_sha256: Sha256Digest,
}

fn discard_stale_live_tree(layout: &StoreLayout) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(&layout.live_root)? {
        let entry = entry?;
        let name = entry.file_name();
        // The lock inode and recovery marker must survive while the lease is held.
        if name == LOCK_FILE || name == WRITE_FENCE_MARKER_FILE || name == HEAD_FILE {
            continue;
        }
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        } else {
            std::fs::remove_file(entry.path())?;
        }
    }
    // Keep the stale HEAD until the discarded entries are durably gone, so an
    // interrupted reset cannot expose the old files as a store with no HEAD.
    sync_directory(&layout.live_root)?;
    std::fs::remove_file(layout.head())?;
    sync_directory(&layout.live_root)
}

impl ProjectImportWrite {
    pub(super) fn begin(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let layout = StoreLayout::resolve(project_root)?;
        layout.create_root()?;
        let write_fence = ProjectImportFenceGuard::acquire_writer(&layout)?;
        Self::begin_locked(layout, write_fence)
    }

    pub(super) fn begin_fenced(fence: Arc<ExclusiveFenceInner>) -> Result<Self, AssetRegistryError> {
        let layout = fence.layout.clone();
        Self::begin_locked(layout, ProjectImportFenceGuard::fenced(fence))
    }

    fn begin_locked(layout: StoreLayout, write_fence: ProjectImportFenceGuard) -> Result<Self, AssetRegistryError> {
        let head = load_head(&layout)?;
        let stale = matches!(head, Head::Stale);
        let snapshot = load_selected(&layout, head)?;
        if stale {
            discard_stale_live_tree(&layout)?;
        }
        let base_generation_sha256 = snapshot.generation_sha256.clone();
        let transaction_id = AssetId::new().to_string();
        create_confined_directory(&layout.project_root, &layout.staging())?;
        let staging_root = layout.staging().join(&transaction_id);
        std::fs::create_dir(&staging_root)?;
        Ok(Self {
            layout,
            transaction_id,
            base_generation_sha256,
            published_generation_sha256: None,
            staging_root,
            registry: snapshot.registry,
            manifests: snapshot.manifests,
            written_targets: BTreeSet::new(),
            object_publication_started: AtomicBool::new(false),
            #[cfg(test)]
            commit_fault: core::sync::atomic::AtomicU8::new(0),
            _write_fence: write_fence,
        })
    }

    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    pub fn into_commit_lease(self) -> ProjectImportCommitLease {
        ProjectImportCommitLease { write: self }
    }

    pub fn base_generation_sha256(&self) -> Option<&Sha256Digest> {
        self.base_generation_sha256.as_ref()
    }

    pub fn open_generation(&self, generation_sha256: &Sha256Digest) -> Result<ProjectImportStore, AssetRegistryError> {
        load_exact(&self.layout, generation_sha256)
    }

    pub fn require_base_generation(&self, expected_generation_sha256: &Sha256Digest) -> Result<(), AssetRegistryError> {
        if self.base_generation_sha256.as_ref() == Some(expected_generation_sha256) {
            return Ok(());
        }
        let actual = self
            .base_generation_sha256
            .as_ref()
            .map_or_else(|| "<none>".to_owned(), ToString::to_string);
        Err(AssetRegistryError::Import(format!(
            "project import HEAD changed: expected generation \
             '{expected_generation_sha256}', found '{actual}'"
        )))
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut AssetRegistry {
        &mut self.registry
    }

    pub fn manifest(&self, target: &ImportTarget) -> Option<&ImportManifest> {
        self.manifests.get(&target.cache_key())
    }

    pub fn manifest_mut(&mut self, target: &ImportTarget) -> &mut ImportManifest {
        let key = target.cache_key();
        self.written_targets.insert(key.clone());
        self.manifests
            .entry(key)
            .or_insert_with(|| ImportManifest::new(target.clone()))
    }

    /// Remove a source's import records from every target in this generation.
    ///
    /// This only subtracts records: untouched target outputs may remain
    /// unmaterialized locally, just as when carrying a checked-out baseline.
    /// Registry removal belongs to the same transaction and is explicit so a
    /// caller can retain a source identity while invalidating its outputs.
    pub fn remove_source_records(&mut self, source: &crate::AssetKey) {
        for manifest in self.manifests.values_mut() {
            manifest.remove_source(source);
        }
    }

    pub fn begin_savepoint(&self) -> Result<ProjectImportSavepoint, AssetRegistryError> {
        let id = AssetId::new().to_string();
        let root = self.staging_root.join("savepoints").join(&id);
        let output_dir = root.join("outputs");
        create_confined_directory(&self.layout.project_root, &output_dir)?;
        Ok(ProjectImportSavepoint {
            layout: self.layout.clone(),
            staging_root: self.staging_root.clone(),
            transaction_id: self.transaction_id.clone(),
            id,
            root,
            output_dir,
        })
    }

    pub fn publish_savepoint(&self, prepared: ProjectImportPreparedSavepoint) -> Result<(), AssetRegistryError> {
        self.object_publication_started.store(true, Ordering::Release);
        let ProjectImportPreparedSavepoint { savepoint, objects } = prepared;
        if savepoint.transaction_id != self.transaction_id
            || savepoint.layout.live_root != self.layout.live_root
            || savepoint.staging_root != self.staging_root
        {
            return Err(AssetRegistryError::Import(
                "import savepoint belongs to a different transaction".to_owned(),
            ));
        }
        validate_savepoint_directory_chain(&savepoint)?;
        for object in &objects {
            self.verify_staged_object(object)?;
        }
        for (ordinal, object) in objects.iter().enumerate() {
            self.publish_object(&savepoint.id, ordinal, object)?;
        }
        Ok(())
    }

    pub fn object_path(&self, object_sha256: &Sha256Digest) -> PathBuf {
        self.layout.object(object_sha256)
    }

    pub fn record_outputs_are_valid(&self, record: &crate::ImportRecord) -> Result<bool, AssetRegistryError> {
        super::read::record_outputs_are_valid(&self.layout.live_root, record)
    }

    pub fn collect_unreferenced_objects(&mut self) -> Result<usize, AssetRegistryError> {
        if self.object_publication_started.load(Ordering::Acquire) {
            return Err(AssetRegistryError::Import(
                "cannot collect project import objects after object publication has started".to_owned(),
            ));
        }
        super::garbage_collection::collect_unreferenced_objects(&self.layout)
    }

    fn verify_staged_object(&self, object: &PreparedObject) -> Result<(), AssetRegistryError> {
        let file = open_confined_regular_file(
            &self.layout.project_root,
            &object.source,
            "importer staged output",
            FileAccess::Read,
        )?;
        let actual = hash_reader(&file)?;
        if actual != object.output.object_sha256 {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} changed after savepoint preparation",
                object.source.display()
            )));
        }
        Ok(())
    }

    fn publish_object(
        &self,
        savepoint_id: &str,
        ordinal: usize,
        object: &PreparedObject,
    ) -> Result<(), AssetRegistryError> {
        let staged_objects = self.staging_root.join("objects");
        create_confined_directory(&self.layout.project_root, &staged_objects)?;
        let staged_copy = staged_objects.join(format!("{savepoint_id}-{ordinal}-{}", object.output.object_sha256));
        let copy_result = self.copy_staged_object(object, &staged_copy);
        if copy_result.is_err() {
            let _ = std::fs::remove_file(&staged_copy);
            let _ = sync_directory(&staged_objects);
            return copy_result;
        }

        let destination = self.layout.object(&object.output.object_sha256);
        let prefix = destination.parent().expect("object path has a prefix");
        let result = (|| {
            create_confined_directory(&self.layout.project_root, prefix)?;
            match std::fs::hard_link(&staged_copy, &destination) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            let mut file = open_confined_regular_file(
                &self.layout.project_root,
                &destination,
                "project import object",
                FileAccess::Flush,
            )?;
            if hash_reader(&file)? != object.output.object_sha256 {
                // The cached regular file is corrupt. The coordinator copy has
                // already been hashed and synced; replace the directory entry
                // atomically so existing readers never observe a partial repair.
                drop(file);
                std::fs::rename(&staged_copy, &destination)?;
                file = open_confined_regular_file(
                    &self.layout.project_root,
                    &destination,
                    "repaired project import object",
                    FileAccess::Flush,
                )?;
                if hash_reader(&file)? != object.output.object_sha256 {
                    return Err(AssetRegistryError::Import(format!(
                        "repaired object {} does not match its SHA-256 digest",
                        destination.display()
                    )));
                }
            }
            file.sync_all()?;
            sync_directory(prefix)?;
            sync_directory(&self.layout.sha256_objects())?;
            sync_directory(&self.layout.objects())?;
            sync_directory(&self.layout.live_root)?;
            Ok(())
        })();
        let remove_result = match std::fs::remove_file(&staged_copy) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AssetRegistryError::from(error)),
        };
        let sync_result = sync_directory(&staged_objects);
        result?;
        remove_result?;
        sync_result
    }

    fn copy_staged_object(&self, object: &PreparedObject, staged_copy: &Path) -> Result<(), AssetRegistryError> {
        let mut source = open_confined_regular_file(
            &self.layout.project_root,
            &object.source,
            "importer staged output",
            FileAccess::Read,
        )?;
        let mut copy = OpenOptions::new().write(true).create_new(true).open(staged_copy)?;
        let mut hasher = Sha256::new();
        let mut chunk = [0u8; 65_536];
        loop {
            let count = source.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            copy.write_all(&chunk[..count])?;
            hasher.update(&chunk[..count]);
        }
        copy.sync_all()?;
        let actual = Sha256Digest::from_bytes(hasher.finalize().into());
        if actual != object.output.object_sha256 {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} changed while being copied for publication",
                object.source.display()
            )));
        }
        Ok(())
    }
}

impl ProjectImportSavepoint {
    pub fn output_dir(&self) -> &Path {
        &self.output_dir
    }

    pub fn prepare(self, staged_paths: &[PathBuf]) -> Result<ProjectImportPreparedSavepoint, AssetRegistryError> {
        validate_savepoint_directory_chain(&self)?;
        let mut sources = BTreeSet::new();
        let mut objects = Vec::with_capacity(staged_paths.len());
        for staged_path in staged_paths {
            let relative = staged_path.strip_prefix(&self.output_dir).map_err(|_| {
                AssetRegistryError::Import(format!(
                    "importer output {} is outside savepoint {}",
                    staged_path.display(),
                    self.output_dir.display()
                ))
            })?;
            validate_relative_components(relative)?;
            let digest = hash_confined_regular_file(&self.layout.project_root, staged_path, "importer staged output")?;
            if !sources.insert(staged_path.clone()) {
                return Err(AssetRegistryError::Duplicate(format!(
                    "staged importer output {}",
                    staged_path.display()
                )));
            }
            objects.push(PreparedObject {
                source: staged_path.clone(),
                output: ProjectImportPreparedOutput { object_sha256: digest },
            });
        }
        Ok(ProjectImportPreparedSavepoint {
            savepoint: self,
            objects,
        })
    }
}

impl ProjectImportPreparedSavepoint {
    pub fn outputs(&self) -> impl ExactSizeIterator<Item = &ProjectImportPreparedOutput> {
        self.objects.iter().map(|object| &object.output)
    }
}

impl ProjectImportPreparedOutput {
    pub fn object_sha256(&self) -> &Sha256Digest {
        &self.object_sha256
    }
}

impl Drop for ProjectImportSavepoint {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Drop for ProjectImportWrite {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.staging_root);
        let _ = std::fs::remove_dir(self.layout.staging());
    }
}

pub(super) fn write_exclusive(path: &Path, contents: &[u8]) -> Result<(), AssetRegistryError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

fn validate_savepoint_directory_chain(savepoint: &ProjectImportSavepoint) -> Result<(), AssetRegistryError> {
    let expected_root = savepoint.staging_root.join("savepoints").join(&savepoint.id);
    if savepoint.root != expected_root || savepoint.output_dir != expected_root.join("outputs") {
        return Err(AssetRegistryError::Import(format!(
            "import savepoint '{}' has a malformed staging layout",
            savepoint.id
        )));
    }
    require_confined_directory(&savepoint.layout.project_root, &savepoint.output_dir)
}

fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    acacia_paths::durable_fs::replace(source, destination)
}
