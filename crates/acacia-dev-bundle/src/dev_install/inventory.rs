use std::{collections::BTreeMap, fs, io::ErrorKind};

use super::{
    bundle_id::BundleId,
    layout::{BundleLayout, NamedBundleLock, ACTIVE_STATE_FILE},
    metadata::{read_active, read_receipt},
    ownership::validate_owned_payload,
    InstallPlatform,
};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleInventoryEntry {
    pub(super) id: BundleId,
    pub(super) selector: String,
    pub(super) platform: InstallPlatform,
    pub(super) active: bool,
}

pub(super) fn bundle_inventory(layout: &BundleLayout) -> Result<Vec<BundleInventoryEntry>, String> {
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    let active = read_active(layout)?;
    let entries = match fs::read_dir(&layout.bundles_root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(format!(
                "read bundle directory {}: {err}",
                layout.bundles_root.display()
            ))
        }
    };
    let mut installed = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|err| format!("read bundle inventory: {err}"))?;
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(|| {
            format!(
                "bundle directory contains a non-UTF-8 entry: {}",
                entry.path().display()
            )
        })?;
        if name == ACTIVE_STATE_FILE {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path()).map_err(|err| {
            format!(
                "inspect bundle inventory entry {}: {err}",
                entry.path().display()
            )
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(format!(
                "unexpected entry in bundle directory: {}",
                entry.path().display()
            ));
        }
        let id = BundleId::parse(name)?;
        let slot = layout.slot(&id);
        slot.validate_paths()?;
        let receipt = read_receipt(&slot)?;
        validate_owned_payload(&slot.payload_dir, &receipt.token)?;
        installed.insert(
            id.clone(),
            BundleInventoryEntry {
                active: active.as_ref() == Some(&id),
                id,
                selector: receipt.selector,
                platform: receipt.platform,
            },
        );
    }
    if let Some(active) = active {
        if !installed.contains_key(&active) {
            return Err(format!("active bundle '{}' is not installed", active));
        }
    }
    Ok(installed.into_values().collect())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;
    use crate::dev_install::{activation::activate_bundle, slot_install::install_bundle_slot};

    fn stage(root: &Path) -> std::path::PathBuf {
        let stage = root.join("stage");
        fs::create_dir_all(stage.join("bin")).unwrap();
        fs::write(stage.join("bin/acacia"), b"cli").unwrap();
        stage
    }

    #[cfg(unix)]
    #[test]
    fn inventory_is_sorted_and_marks_one_active_slot() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let source = stage(temp.path());
        for id in ["zeta", "alpha"] {
            let slot = layout.slot(&BundleId::parse(id).unwrap());
            install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
        }
        activate_bundle(
            &layout,
            &BundleId::parse("zeta").unwrap(),
            InstallPlatform::Ubuntu,
        )
        .unwrap();

        let inventory = bundle_inventory(&layout).unwrap();

        assert_eq!(
            inventory
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
        assert!(!inventory[0].active);
        assert!(inventory[1].active);
    }
}
