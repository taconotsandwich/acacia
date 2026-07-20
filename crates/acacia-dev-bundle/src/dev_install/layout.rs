use std::{
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::PathBuf,
};

use super::{
    bundle_id::BundleId, canonicalize_available_path, validate_managed_directory,
    validate_metadata_entry, validate_stable_prefix,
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
}

impl BundleLayout {
    pub(super) fn resolve(
        prefix: Option<&std::path::Path>,
        home: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        let prefix = match prefix {
            Some(prefix) => canonicalize_available_path(prefix, "--prefix")?,
            None => {
                let home = canonicalize_available_path(
                    home.ok_or_else(|| "HOME is not set; pass --prefix explicitly".to_string())?,
                    "HOME",
                )?;
                canonicalize_available_path(&home.join(".local"), "default install prefix")?
            }
        };
        let tree_root = prefix.join("share/acacia");
        let bundles_root = tree_root.join(BUNDLES_DIRECTORY);
        Ok(Self {
            bin_dir: prefix.join("bin"),
            active_path: bundles_root.join(ACTIVE_STATE_FILE),
            lock_path: tree_root.join(BUNDLE_LOCK_FILE),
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

    pub(super) fn validate_paths(&self) -> Result<(), String> {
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
    file: fs::File,
}

impl Drop for NamedBundleLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl NamedBundleLock {
    pub(super) fn acquire(layout: &BundleLayout) -> Result<Self, String> {
        validate_stable_prefix(&layout.prefix)?;
        layout.validate_paths()?;
        fs::create_dir_all(&layout.tree_root)
            .map_err(|err| format!("create {}: {err}", layout.tree_root.display()))?;
        layout.validate_paths()?;
        validate_stable_prefix(&layout.prefix)?;
        let create_lock = match fs::symlink_metadata(&layout.lock_path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => false,
            Ok(_) => {
                return Err(format!(
                    "development bundle lock is not a regular file: {}",
                    layout.lock_path.display()
                ));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => {
                return Err(format!(
                    "inspect lock {}: {err}",
                    layout.lock_path.display()
                ));
            }
        };
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        if create_lock {
            options.create_new(true);
        }
        let file = options.open(&layout.lock_path).map_err(|err| {
            format!(
                "open development bundle lock {}: {err}",
                layout.lock_path.display()
            )
        })?;
        let metadata = fs::symlink_metadata(&layout.lock_path)
            .map_err(|err| format!("inspect lock {}: {err}", layout.lock_path.display()))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(format!(
                "development bundle lock is not a regular file: {}",
                layout.lock_path.display()
            ));
        }
        file.try_lock().map_err(|err| {
            format!(
                "another development bundle operation owns {}: {err}",
                layout.lock_path.display()
            )
        })?;
        Ok(Self { file })
    }
}

impl SlotLocations {
    pub(super) fn validate_paths(&self) -> Result<(), String> {
        validate_managed_directory(&self.slot_dir)?;
        validate_metadata_entry(&self.receipt_path)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn resolves_named_slot_layout() {
        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().join("prefix");
        let expected_prefix = fs::canonicalize(temp.path()).unwrap().join("prefix");
        let layout = BundleLayout::resolve(Some(&prefix), None).unwrap();
        let slot = layout.slot(&BundleId::parse("nightly").unwrap());

        assert_eq!(layout.prefix, expected_prefix);
        assert_eq!(
            layout.bundles_root,
            expected_prefix.join("share/acacia/dev-bundles")
        );
        assert_eq!(layout.active_path, layout.bundles_root.join("active.json"));
        assert_eq!(slot.slot_dir, layout.bundles_root.join("nightly"));
        assert_eq!(slot.payload_dir, slot.slot_dir.join("payload"));
        assert_eq!(slot.receipt_path, slot.slot_dir.join("receipt.json"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_prefix_resolves_to_its_canonical_location() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real");
        let alias = temp.path().join("alias");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &alias).unwrap();

        let layout = BundleLayout::resolve(Some(&alias), None).unwrap();

        assert_eq!(layout.prefix, fs::canonicalize(real).unwrap());
    }
}
