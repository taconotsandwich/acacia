use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

use crate::InstallError;

use super::{
    InstallPlatform,
    bundle_id::BundleId,
    layout::{ACTIVE_STATE_FILE, BundleLayout, NamedBundleLock},
    metadata::{read_active, read_receipt},
    ownership::validate_owned_payload,
};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleInventoryEntry {
    pub(super) id: BundleId,
    pub(super) selector: String,
    pub(super) platform: InstallPlatform,
    pub(super) active: bool,
    /// The selector no longer names a bundle the workspace at `root` builds.
    pub(super) outdated: bool,
}

pub(super) fn bundle_inventory(layout: &BundleLayout, root: &Path) -> Result<Vec<BundleInventoryEntry>, InstallError> {
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    let active = read_active(layout)?;
    let entries = match fs::read_dir(&layout.bundles_root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(InstallError::IO {
                action: "read bundle directory",
                path: layout.bundles_root.clone(),
                source,
            });
        }
    };
    let mut installed = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|source| InstallError::IOAction {
            action: "read bundle inventory",
            source,
        })?;
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(|| InstallError::InvalidPathKind {
            reason: "bundle directory contains a non-UTF-8 entry",
            path: entry.path(),
        })?;
        if name == ACTIVE_STATE_FILE {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path()).map_err(|source| InstallError::IO {
            action: "inspect bundle inventory entry",
            path: entry.path(),
            source,
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(InstallError::InvalidPathKind {
                reason: "unexpected entry in bundle directory",
                path: entry.path(),
            });
        }
        let id = BundleId::parse(name)?;
        let slot = layout.slot(&id);
        slot.validate_paths()?;
        let receipt = read_receipt(&slot)?;
        validate_owned_payload(&slot.payload_dir, &receipt)?;
        installed.insert(
            id.clone(),
            BundleInventoryEntry {
                active: active.as_ref() == Some(&id),
                id,
                outdated: !crate::dev_bundle::selector_is_current(root, &receipt.selector),
                selector: receipt.selector,
                platform: receipt.platform,
            },
        );
    }
    if let Some(active) = active
        && !installed.contains_key(&active)
    {
        return Err(InstallError::ActiveBundleNotInstalled { id: active.to_string() });
    }
    Ok(installed.into_values().collect())
}

#[cfg(all(test, unix))]
#[path = "../tests/dev_install/inventory/mod.rs"]
mod tests;
