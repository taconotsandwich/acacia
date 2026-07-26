use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_core::AssetId;
use sha2::{Digest, Sha256};

use crate::{
    hash::hash_reader, hash_bytes, AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget,
    ImporterCatalog, Sha256Digest,
};

use super::layout::{
    create_confined_directory, optional_metadata, require_confined_directory, require_file,
    sync_directory, StoreLayout, GENERATION_FILE, MANIFESTS_DIR, REGISTRY_FILE,
};
use super::read::{load_current, load_generation, validated_output_path};
use super::schema::{GenerationFile, GenerationManifest, HeadFile};
use super::secure_fs::{
    hash_confined_regular_file, open_confined_regular_file, validate_relative_components,
};
use super::ProjectImportStore;

pub struct ProjectImportWrite {
    layout: StoreLayout,
    transaction_id: String,
    base_generation_sha256: Option<Sha256Digest>,
    staging_root: PathBuf,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
    object_publication_started: AtomicBool,
    _lock: File,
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

struct PreparedObject {
    source: PathBuf,
    output: ProjectImportPreparedOutput,
}

impl ProjectImportWrite {
    pub(super) fn begin(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let layout = StoreLayout::resolve(project_root)?;
        layout.create_root()?;
        let lock_path = layout.lock();
        match std::fs::symlink_metadata(&lock_path) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "project import writer lock {} is not a regular file",
                    lock_path.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|source| AssetRegistryError::ImportWriterLeaseOpen {
                path: lock_path.clone(),
                source,
            })?;
        require_file(&lock_path, "project import writer lock")?;
        lock.lock()
            .map_err(|source| AssetRegistryError::ImportWriterLeaseAcquire {
                path: lock_path.clone(),
                source,
            })?;

        let snapshot = load_current(&layout)?;
        let base_generation_sha256 = snapshot.generation_sha256.clone();
        let transaction_id = AssetId::new().to_string();
        create_confined_directory(&layout.project_root, &layout.staging())?;
        let staging_root = layout.staging().join(&transaction_id);
        std::fs::create_dir(&staging_root)?;
        Ok(Self {
            layout,
            transaction_id,
            base_generation_sha256,
            staging_root,
            registry: snapshot.registry,
            manifests: snapshot.manifests,
            object_publication_started: AtomicBool::new(false),
            _lock: lock,
        })
    }

    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    pub fn base_generation_sha256(&self) -> Option<&Sha256Digest> {
        self.base_generation_sha256.as_ref()
    }

    pub fn require_base_generation(
        &self,
        expected_generation_sha256: &Sha256Digest,
    ) -> Result<(), AssetRegistryError> {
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
        self.manifests
            .entry(target.cache_key())
            .or_insert_with(|| ImportManifest::new(target.clone()))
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

    pub fn publish_savepoint(
        &self,
        prepared: ProjectImportPreparedSavepoint,
    ) -> Result<(), AssetRegistryError> {
        self.object_publication_started
            .store(true, Ordering::Release);
        let ProjectImportPreparedSavepoint { savepoint, objects } = prepared;
        if savepoint.transaction_id != self.transaction_id
            || savepoint.layout.root != self.layout.root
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

    pub fn record_outputs_are_valid(
        &self,
        record: &crate::ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        super::read::record_outputs_are_valid(&self.layout.root, record)
    }

    pub fn collect_unreferenced_objects(&mut self) -> Result<usize, AssetRegistryError> {
        if self.object_publication_started.load(Ordering::Acquire) {
            return Err(AssetRegistryError::Import(
                "cannot collect project import objects after object publication has started"
                    .to_owned(),
            ));
        }
        super::garbage_collection::collect_unreferenced_objects(&self.layout)
    }

    fn verify_staged_object(&self, object: &PreparedObject) -> Result<(), AssetRegistryError> {
        let file = open_confined_regular_file(
            &self.layout.project_root,
            &object.source,
            "importer staged output",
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
        let staged_copy = staged_objects.join(format!(
            "{savepoint_id}-{ordinal}-{}",
            object.output.object_sha256
        ));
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
            let file = open_confined_regular_file(
                &self.layout.project_root,
                &destination,
                "project import object",
            )?;
            let actual = hash_reader(&file)?;
            if actual != object.output.object_sha256 {
                return Err(AssetRegistryError::Import(format!(
                    "object destination {} does not match its SHA-256 digest",
                    destination.display()
                )));
            }
            file.sync_all()?;
            sync_directory(prefix)?;
            sync_directory(&self.layout.sha256_objects())?;
            sync_directory(&self.layout.objects())?;
            sync_directory(&self.layout.root)?;
            Ok(())
        })();
        let remove_result = std::fs::remove_file(&staged_copy).map_err(AssetRegistryError::from);
        let sync_result = sync_directory(&staged_objects);
        result?;
        remove_result?;
        sync_result
    }

    fn copy_staged_object(
        &self,
        object: &PreparedObject,
        staged_copy: &Path,
    ) -> Result<(), AssetRegistryError> {
        let mut source = open_confined_regular_file(
            &self.layout.project_root,
            &object.source,
            "importer staged output",
        )?;
        let mut copy = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staged_copy)?;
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

    pub fn commit(self) -> Result<ProjectImportStore, AssetRegistryError> {
        let registry_source = self.registry.to_toml()?;
        let registry_sha256 = hash_bytes(registry_source.as_bytes());
        let mut manifest_sources = Vec::with_capacity(self.manifests.len());
        let mut descriptor_entries = Vec::with_capacity(self.manifests.len());
        for (target_key, manifest) in &self.manifests {
            if manifest.target().cache_key() != *target_key {
                return Err(AssetRegistryError::Import(format!(
                    "manifest map key '{target_key}' does not match target '{}'",
                    manifest.target().cache_key()
                )));
            }
            self.validate_manifest_outputs(manifest)?;
            let source = manifest.to_toml()?;
            let manifest_sha256 = hash_bytes(source.as_bytes());
            descriptor_entries.push(GenerationManifest {
                target_key: target_key.clone(),
                target: manifest.target().clone(),
                manifest_sha256,
            });
            manifest_sources.push((target_key.clone(), source));
        }
        let descriptor = GenerationFile::new(registry_sha256, descriptor_entries)?;
        let generation_sha256 = descriptor.sha256()?;
        let staged_generation = self.stage_generation(
            &generation_sha256,
            &descriptor,
            &registry_source,
            &manifest_sources,
        )?;

        self.publish_generation(&generation_sha256, &staged_generation)?;
        self.write_head(&generation_sha256)?;
        load_generation(&self.layout, &generation_sha256)
    }

    pub fn activate_generation(
        self,
        expected_generation_sha256: &Sha256Digest,
        generation_sha256: &Sha256Digest,
        catalog: &ImporterCatalog,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        self.require_base_generation(expected_generation_sha256)?;
        let candidate = load_generation(&self.layout, generation_sha256)?;
        catalog.validate_registry(candidate.registry())?;
        self.write_head(generation_sha256)?;
        load_generation(&self.layout, generation_sha256)
    }

    fn validate_manifest_outputs(
        &self,
        manifest: &ImportManifest,
    ) -> Result<(), AssetRegistryError> {
        for record in manifest.all_records() {
            for output in &record.outputs {
                validated_output_path(&self.layout.root, output)?;
            }
        }
        Ok(())
    }

    fn stage_generation(
        &self,
        generation_sha256: &Sha256Digest,
        descriptor: &GenerationFile,
        registry_source: &str,
        manifests: &[(String, String)],
    ) -> Result<PathBuf, AssetRegistryError> {
        let generation = self
            .staging_root
            .join("generation")
            .join(generation_sha256.as_str());
        let manifest_dir = generation.join(MANIFESTS_DIR);
        create_confined_directory(&self.layout.project_root, &manifest_dir)?;
        write_exclusive(
            &generation.join(GENERATION_FILE),
            &descriptor.canonical_bytes()?,
        )?;
        write_exclusive(&generation.join(REGISTRY_FILE), registry_source.as_bytes())?;
        for (target_key, source) in manifests {
            write_exclusive(
                &manifest_dir.join(format!("{target_key}.toml")),
                source.as_bytes(),
            )?;
        }
        sync_directory(&manifest_dir)?;
        sync_directory(&generation)?;
        Ok(generation)
    }

    fn publish_generation(
        &self,
        generation_sha256: &Sha256Digest,
        staged_generation: &Path,
    ) -> Result<(), AssetRegistryError> {
        create_confined_directory(&self.layout.project_root, &self.layout.generations())?;
        let destination = self.layout.generation(generation_sha256);
        if optional_metadata(&destination)?.is_some() {
            load_generation(&self.layout, generation_sha256)?;
            return Ok(());
        }
        std::fs::rename(staged_generation, &destination)?;
        sync_directory(&self.layout.generations())?;
        Ok(())
    }

    fn write_head(&self, generation_sha256: &Sha256Digest) -> Result<(), AssetRegistryError> {
        let head = HeadFile::new(generation_sha256.clone());
        let staged_head = self.staging_root.join("HEAD");
        write_exclusive(&staged_head, &head.canonical_bytes()?)?;
        let destination = self.layout.head();
        match std::fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "project import HEAD {} is not a regular file",
                    destination.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        replace_file(&staged_head, &destination)?;
        sync_directory(&self.layout.root)
    }
}

impl ProjectImportSavepoint {
    pub fn output_dir(&self) -> &Path {
        &self.output_dir
    }

    pub fn prepare(
        self,
        staged_paths: &[PathBuf],
    ) -> Result<ProjectImportPreparedSavepoint, AssetRegistryError> {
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
            let digest = hash_confined_regular_file(
                &self.layout.project_root,
                staged_path,
                "importer staged output",
            )?;
            if !sources.insert(staged_path.clone()) {
                return Err(AssetRegistryError::Duplicate(format!(
                    "staged importer output {}",
                    staged_path.display()
                )));
            }
            objects.push(PreparedObject {
                source: staged_path.clone(),
                output: ProjectImportPreparedOutput {
                    object_sha256: digest,
                },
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

fn write_exclusive(path: &Path, contents: &[u8]) -> Result<(), AssetRegistryError> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

fn validate_savepoint_directory_chain(
    savepoint: &ProjectImportSavepoint,
) -> Result<(), AssetRegistryError> {
    let expected_root = savepoint
        .staging_root
        .join("savepoints")
        .join(&savepoint.id);
    if savepoint.root != expected_root || savepoint.output_dir != expected_root.join("outputs") {
        return Err(AssetRegistryError::Import(format!(
            "import savepoint '{}' has a malformed staging layout",
            savepoint.id
        )));
    }
    require_confined_directory(&savepoint.layout.project_root, &savepoint.output_dir)
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let source = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let destination = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
