use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{hash_bytes, AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget};

use super::layout::{
    canonical_relative_path, create_confined_directory, optional_metadata,
    require_confined_directory, require_directory, require_file, sync_directory, StoreLayout,
    ARTIFACTS_DIR, GENERATION_FILE, MANIFESTS_DIR, REGISTRY_FILE,
};
use super::read::{load_current, load_generation, validated_output_path};
use super::schema::{GenerationFile, GenerationManifest, HeadFile};
use super::secure_fs::{
    hash_confined_regular_file, sorted_entries, sync_tree, validate_relative_components,
};
use super::ProjectImportStore;

pub struct ProjectImportWrite {
    layout: StoreLayout,
    transaction_id: String,
    base_generation_sha256: Option<String>,
    staging_root: PathBuf,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
    _lock: File,
}

pub struct ProjectImportSavepoint {
    layout: StoreLayout,
    staging_root: PathBuf,
    transaction_id: String,
    id: String,
    target: ImportTarget,
    root: PathBuf,
    output_dir: PathBuf,
}

pub struct ProjectImportPreparedSavepoint {
    savepoint: ProjectImportSavepoint,
    moves: Vec<PreparedArtifact>,
}

pub struct ProjectImportPreparedOutput {
    store_path: String,
    sha256: String,
}

struct PreparedArtifact {
    source: PathBuf,
    destination: PathBuf,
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
            _lock: lock,
        })
    }

    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    pub fn base_generation_sha256(&self) -> Option<&str> {
        self.base_generation_sha256.as_deref()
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

    pub fn begin_savepoint(
        &self,
        target: &ImportTarget,
    ) -> Result<ProjectImportSavepoint, AssetRegistryError> {
        let id = AssetId::new().to_string();
        let root = self.staging_root.join("savepoints").join(&id);
        let output_dir = root.join("outputs");
        create_confined_directory(&self.layout.project_root, &output_dir)?;
        Ok(ProjectImportSavepoint {
            layout: self.layout.clone(),
            staging_root: self.staging_root.clone(),
            transaction_id: self.transaction_id.clone(),
            id,
            target: target.clone(),
            root,
            output_dir,
        })
    }

    pub fn publish_savepoint(
        &self,
        prepared: ProjectImportPreparedSavepoint,
    ) -> Result<(), AssetRegistryError> {
        let ProjectImportPreparedSavepoint { savepoint, moves } = prepared;
        if savepoint.transaction_id != self.transaction_id
            || savepoint.layout.root != self.layout.root
            || savepoint.staging_root != self.staging_root
        {
            return Err(AssetRegistryError::Import(
                "import savepoint belongs to a different transaction".to_owned(),
            ));
        }
        let artifact_root = self
            .staging_root
            .join(ARTIFACTS_DIR)
            .join(savepoint.target.cache_key())
            .join(&self.transaction_id)
            .join(&savepoint.id);
        validate_savepoint_directory_chain(&savepoint)?;
        for artifact in &moves {
            let digest = hash_confined_regular_file(
                &self.layout.project_root,
                &artifact.source,
                "importer staged output",
            )?;
            if digest != artifact.output.sha256 {
                return Err(AssetRegistryError::Import(format!(
                    "importer output {} changed after savepoint preparation",
                    artifact.source.display()
                )));
            }
        }

        let result = (|| {
            create_confined_directory(&self.layout.project_root, &artifact_root)?;
            for artifact in &moves {
                let parent = artifact
                    .destination
                    .parent()
                    .expect("artifact has a parent");
                create_confined_directory(&self.layout.project_root, parent)?;
                std::fs::rename(&artifact.source, &artifact.destination)?;
                let digest = hash_confined_regular_file(
                    &self.layout.project_root,
                    &artifact.destination,
                    "published staged artifact",
                )?;
                if digest != artifact.output.sha256 {
                    return Err(AssetRegistryError::Import(format!(
                        "published artifact {} changed during savepoint publication",
                        artifact.destination.display()
                    )));
                }
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&artifact_root);
        }
        result
    }

    pub fn output_path(&self, store_relative: &str) -> Result<PathBuf, AssetRegistryError> {
        let relative = canonical_relative_path(store_relative)?;
        if relative
            .components()
            .nth(2)
            .is_some_and(|component| component.as_os_str() == self.transaction_id.as_str())
            && relative.starts_with(ARTIFACTS_DIR)
        {
            return Ok(self.staging_root.join(relative));
        }
        Ok(self.layout.root.join(relative))
    }

    pub fn record_outputs_are_valid(
        &self,
        target: &ImportTarget,
        record: &crate::ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        if record.outputs.is_empty() {
            return Ok(false);
        }
        let transaction_prefix = Path::new(ARTIFACTS_DIR)
            .join(target.cache_key())
            .join(&self.transaction_id);
        for output in &record.outputs {
            let relative = canonical_relative_path(&output.output_path)?;
            if relative.starts_with(&transaction_prefix) {
                let staged = self.staging_root.join(&relative);
                match std::fs::symlink_metadata(&staged) {
                    Ok(metadata) if metadata.file_type().is_file() => {}
                    Ok(_) => {
                        return Err(AssetRegistryError::Import(format!(
                            "staged artifact {} is not a regular file",
                            staged.display()
                        )))
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                    Err(error) => return Err(error.into()),
                }
                if hash_confined_regular_file(
                    &self.layout.project_root,
                    &staged,
                    "staged artifact",
                )? != output.output_hash
                {
                    return Ok(false);
                }
            } else if !super::read::output_is_valid(&self.layout.root, target, output)? {
                return Ok(false);
            }
        }
        Ok(true)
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

        self.publish_artifacts()?;
        self.publish_generation(&generation_sha256, &staged_generation)?;
        self.write_head(&generation_sha256)?;
        load_generation(&self.layout, &generation_sha256)
    }

    pub(super) fn activate(
        self,
        generation_sha256: &str,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        load_generation(&self.layout, generation_sha256)?;
        self.write_head(generation_sha256)?;
        load_generation(&self.layout, generation_sha256)
    }

    fn validate_manifest_outputs(
        &self,
        manifest: &ImportManifest,
    ) -> Result<(), AssetRegistryError> {
        let transaction_prefix = Path::new(ARTIFACTS_DIR)
            .join(manifest.target().cache_key())
            .join(&self.transaction_id);
        for record in manifest.all_records() {
            for output in &record.outputs {
                super::read::validate_output_reference(
                    &self.layout.root,
                    manifest.target(),
                    output,
                )?;
                let relative = canonical_relative_path(&output.output_path)?;
                if relative.starts_with(&transaction_prefix) {
                    let staged = self.staging_root.join(&relative);
                    require_file(&staged, "staged project import artifact")?;
                    if hash_confined_regular_file(
                        &self.layout.project_root,
                        &staged,
                        "staged artifact",
                    )? != output.output_hash
                    {
                        return Err(AssetRegistryError::Import(format!(
                            "staged artifact {} does not match manifest hash",
                            staged.display()
                        )));
                    }
                } else {
                    validated_output_path(&self.layout.root, manifest.target(), output)?;
                }
            }
        }
        Ok(())
    }

    fn stage_generation(
        &self,
        generation_sha256: &str,
        descriptor: &GenerationFile,
        registry_source: &str,
        manifests: &[(String, String)],
    ) -> Result<PathBuf, AssetRegistryError> {
        let generation = self.staging_root.join("generation").join(generation_sha256);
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

    fn publish_artifacts(&self) -> Result<(), AssetRegistryError> {
        let staged_artifacts = self.staging_root.join(ARTIFACTS_DIR);
        match optional_metadata(&staged_artifacts)? {
            None => return Ok(()),
            Some(metadata) if metadata.file_type().is_dir() => {}
            Some(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "staged project import artifacts {} is not a regular directory",
                    staged_artifacts.display()
                )))
            }
        }
        create_confined_directory(&self.layout.project_root, &self.layout.artifacts())?;
        for target_entry in sorted_entries(&staged_artifacts)? {
            require_directory(&target_entry, "staged target artifacts")?;
            let target_name = target_entry
                .file_name()
                .expect("target artifact directory has a name");
            let staged_transaction = target_entry.join(&self.transaction_id);
            require_directory(&staged_transaction, "staged artifact transaction")?;
            sync_tree(&staged_transaction)?;
            let target_root = self.layout.artifacts().join(target_name);
            create_confined_directory(&self.layout.project_root, &target_root)?;
            let destination = target_root.join(&self.transaction_id);
            if optional_metadata(&destination)?.is_some() {
                return Err(AssetRegistryError::Import(format!(
                    "artifact transaction destination {} already exists",
                    destination.display()
                )));
            }
            std::fs::rename(&staged_transaction, &destination)?;
            sync_directory(&target_root)?;
        }
        sync_directory(&self.layout.artifacts())?;
        Ok(())
    }

    fn publish_generation(
        &self,
        generation_sha256: &str,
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

    fn write_head(&self, generation_sha256: &str) -> Result<(), AssetRegistryError> {
        let head = HeadFile::new(generation_sha256.to_owned());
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
        let artifact_root = Path::new(ARTIFACTS_DIR)
            .join(self.target.cache_key())
            .join(&self.transaction_id)
            .join(&self.id);
        let mut destinations = BTreeSet::new();
        let mut moves = Vec::with_capacity(staged_paths.len());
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
            let store_relative_path = artifact_root.join(relative);
            let store_relative = store_relative_path.to_str().ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "artifact path {} is not UTF-8",
                    store_relative_path.display()
                ))
            })?;
            if store_relative.contains('\\') {
                return Err(AssetRegistryError::Import(format!(
                    "artifact path '{}' contains a non-canonical separator",
                    store_relative
                )));
            }
            let destination = self.staging_root.join(&store_relative_path);
            if !destinations.insert(destination.clone()) {
                return Err(AssetRegistryError::Duplicate(format!(
                    "staged artifact {}",
                    destination.display()
                )));
            }
            moves.push(PreparedArtifact {
                source: staged_path.clone(),
                destination,
                output: ProjectImportPreparedOutput {
                    store_path: store_relative.to_owned(),
                    sha256: digest,
                },
            });
        }
        Ok(ProjectImportPreparedSavepoint {
            savepoint: self,
            moves,
        })
    }
}

impl ProjectImportPreparedSavepoint {
    pub fn outputs(&self) -> impl ExactSizeIterator<Item = &ProjectImportPreparedOutput> {
        self.moves.iter().map(|artifact| &artifact.output)
    }
}

impl ProjectImportPreparedOutput {
    pub fn store_path(&self) -> &str {
        &self.store_path
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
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
