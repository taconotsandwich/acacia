use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::PathBuf,
};

use acacia_file_lock::FileLock;

use crate::InstallError;

use super::{
    bundle_id::BundleId, canonicalize_available_path, validate_managed_directory, validate_metadata_entry,
    validate_stable_prefix,
};

pub(super) const ACTIVE_STATE_FILE: &str = "active.json";
pub(super) const BUNDLES_DIRECTORY: &str = "dev-bundles";
pub(super) const BUNDLE_LOCK_FILE: &str = ".dev-bundles.lock";
pub(super) const SLOT_RECEIPT_FILE: &str = "receipt.json";

#[derive(Debug)]
pub(super) struct BundleLayout {
    pub(super) prefix: PathBuf,
    pub(super) bin_dir: PathBuf,
    pub(super) tree_root: PathBuf,
    pub(super) bundles_root: PathBuf,
    pub(super) active_path: PathBuf,
    pub(super) lock_path: PathBuf,
    pub(super) nuget_config: Option<PathBuf>,
    pub(super) nuget_packages: Option<PathBuf>,
}

impl BundleLayout {
    pub(super) fn resolve(
        prefix: Option<&std::path::Path>,
        home: Option<&std::path::Path>,
    ) -> Result<Self, InstallError> {
        let resolved_home = home.map(|path| canonicalize_available_path(path, "HOME")).transpose()?;
        let prefix = match prefix {
            Some(prefix) => canonicalize_available_path(prefix, "--prefix")?,
            None => {
                let home = resolved_home.as_deref().ok_or(InstallError::HomeNotSet)?;
                canonicalize_available_path(&home.join(".local"), "default install prefix")?
            }
        };
        let tree_root = prefix.join("share/acacia");
        let bundles_root = tree_root.join(BUNDLES_DIRECTORY);
        Ok(Self {
            bin_dir: prefix.join("bin"),
            active_path: bundles_root.join(ACTIVE_STATE_FILE),
            lock_path: tree_root.join(BUNDLE_LOCK_FILE),
            nuget_config: resolved_home
                .as_deref()
                .map(crate::nuget_source::user_nuget_config_path),
            nuget_packages: resolved_home
                .as_deref()
                .map(crate::nuget_source::user_nuget_packages_dir),
            prefix,
            tree_root,
            bundles_root,
        })
    }

    pub(super) fn slot(&self, id: &BundleId) -> SlotLocations {
        let slot_dir = self.bundles_root.join(id.as_str());
        SlotLocations {
            id: id.clone(),
            payload_dir: slot_dir.join("payload"),
            receipt_path: slot_dir.join(SLOT_RECEIPT_FILE),
            slot_dir,
        }
    }

    pub(super) fn validate_paths(&self) -> Result<(), InstallError> {
        validate_managed_directory(&self.prefix)?;
        validate_managed_directory(&self.prefix.join("share"))?;
        validate_managed_directory(&self.tree_root)?;
        validate_managed_directory(&self.bundles_root)?;
        validate_managed_directory(&self.bin_dir)?;
        validate_metadata_entry(&self.active_path)
    }
}

#[derive(Debug)]
pub(super) struct SlotLocations {
    pub(super) id: BundleId,
    pub(super) slot_dir: PathBuf,
    pub(super) payload_dir: PathBuf,
    pub(super) receipt_path: PathBuf,
}

#[derive(Debug)]
pub(super) struct NamedBundleLock {
    _lock: FileLock,
}

impl NamedBundleLock {
    pub(super) fn acquire(layout: &BundleLayout) -> Result<Self, InstallError> {
        validate_stable_prefix(&layout.prefix)?;
        layout.validate_paths()?;
        fs::create_dir_all(&layout.tree_root).map_err(|source| InstallError::IO {
            action: "create",
            path: layout.tree_root.clone(),
            source,
        })?;
        layout.validate_paths()?;
        validate_stable_prefix(&layout.prefix)?;
        let create_lock = match fs::symlink_metadata(&layout.lock_path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => false,
            Ok(_) => {
                return Err(InstallError::InvalidPathKind {
                    reason: "development bundle lock is not a regular file",
                    path: layout.lock_path.clone(),
                });
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(source) => {
                return Err(InstallError::IO {
                    action: "inspect lock",
                    path: layout.lock_path.clone(),
                    source,
                });
            }
        };
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        if create_lock {
            options.create_new(true);
        }
        let file = options.open(&layout.lock_path).map_err(|source| InstallError::IO {
            action: "open development bundle lock",
            path: layout.lock_path.clone(),
            source,
        })?;
        let metadata = fs::symlink_metadata(&layout.lock_path).map_err(|source| InstallError::IO {
            action: "inspect lock",
            path: layout.lock_path.clone(),
            source,
        })?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(InstallError::InvalidPathKind {
                reason: "development bundle lock is not a regular file",
                path: layout.lock_path.clone(),
            });
        }
        let lock = FileLock::try_lock(file).map_err(|source| InstallError::AcquireLock {
            owner: "development bundle operation",
            path: layout.lock_path.clone(),
            source,
        })?;
        Ok(Self { _lock: lock })
    }
}

impl SlotLocations {
    pub(super) fn validate_paths(&self) -> Result<(), InstallError> {
        validate_managed_directory(&self.slot_dir)?;
        validate_metadata_entry(&self.receipt_path)
    }
}

#[cfg(test)]
#[path = "../tests/dev_install/layout/mod.rs"]
mod tests;
