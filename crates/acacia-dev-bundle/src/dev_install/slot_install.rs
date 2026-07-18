use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    activation::{apply_transition, preflight_transition, CommandTransition},
    copy::copy_path_following_file_links,
    layout::{BundleLayout, NamedBundleLock, SlotLocations},
    metadata::{
        read_active, read_optional_receipt, write_receipt_atomic, BundleReceipt, BundleShape,
        COMMANDS,
    },
    ownership::{
        path_entry_exists, remove_owned_directory, sibling_transaction_path, transaction_token,
        validate_owned_payload, write_owner,
    },
    InstallPlatform,
};

pub(super) fn install_bundle_slot(
    source: &Path,
    selector: &str,
    platform: InstallPlatform,
    layout: &BundleLayout,
    slot: &SlotLocations,
) -> Result<PathBuf, String> {
    let shape = staged_shape(source, platform)?;
    let commands = staged_commands(source, shape)?;
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    slot.validate_paths()?;
    let active = read_active(layout)?;
    let old = read_optional_receipt(slot)?;
    preflight_slot(old.as_ref(), platform, slot)?;

    let token = transaction_token();
    let receipt = BundleReceipt {
        id: slot.id.clone(),
        selector: selector.to_string(),
        platform,
        shape,
        token,
        commands,
    };
    let transition = if active.as_ref() == Some(&slot.id) {
        let old_receipt = old
            .as_ref()
            .ok_or_else(|| format!("active bundle '{}' has no installed receipt", slot.id))?;
        Some(preflight_transition(
            layout,
            Some((slot, old_receipt)),
            (slot, &receipt),
        )?)
    } else {
        None
    };
    let backup = old
        .as_ref()
        .map(|old| sibling_transaction_path(&slot.payload_dir, "backup", &old.token))
        .transpose()?;
    fs::create_dir_all(&layout.bundles_root)
        .map_err(|err| format!("create {}: {err}", layout.bundles_root.display()))?;
    layout.validate_paths()?;
    if old.is_none() {
        fs::create_dir(&slot.slot_dir)
            .map_err(|err| format!("create bundle slot {}: {err}", slot.slot_dir.display()))?;
    }
    slot.validate_paths()?;
    let staged = sibling_transaction_path(&slot.payload_dir, "stage", &receipt.token)?;
    if let Err(error) = copy_path_following_file_links(source, &staged)
        .and_then(|()| write_owner(&staged, &receipt.token))
    {
        let _ = fs::remove_dir_all(&staged);
        cleanup_empty_new_slot(old.as_ref(), slot);
        return Err(error);
    }
    if let Some(backup) = &backup {
        if let Err(err) = fs::rename(&slot.payload_dir, backup) {
            let error = format!(
                "move previous bundle {} to {}: {err}",
                slot.payload_dir.display(),
                backup.display()
            );
            let _ = remove_owned_directory(&staged, &receipt.token);
            return Err(error);
        }
    }
    if let Err(error) = activate_staged(
        &staged,
        &receipt,
        old.as_ref(),
        backup.as_deref(),
        slot,
        transition.as_ref(),
    ) {
        return Err(error);
    }
    if let (Some(backup), Some(old)) = (backup, old.as_ref()) {
        if let Err(err) = remove_owned_directory(&backup, &old.token) {
            eprintln!(
                "warning: upgraded bundle successfully but could not remove backup {}: {err}",
                backup.display()
            );
        }
    }
    Ok(slot.payload_dir.clone())
}

fn preflight_slot(
    old: Option<&BundleReceipt>,
    platform: InstallPlatform,
    slot: &SlotLocations,
) -> Result<(), String> {
    let slot_exists = path_entry_exists(&slot.slot_dir)?;
    match old {
        Some(receipt) => {
            if !slot_exists {
                return Err(format!(
                    "recorded bundle slot is missing: {}",
                    slot.slot_dir.display()
                ));
            }
            if receipt.platform != platform {
                return Err(format!(
                    "bundle '{}' targets '{}'; uninstall it before installing for '{}'",
                    slot.id,
                    receipt.platform.id(),
                    platform.id()
                ));
            }
            validate_owned_payload(&slot.payload_dir, &receipt.token)
        }
        None if slot_exists => Err(format!(
            "refusing to replace unowned bundle slot {}",
            slot.slot_dir.display()
        )),
        None => Ok(()),
    }
}

fn activate_staged(
    staged: &Path,
    receipt: &BundleReceipt,
    old: Option<&BundleReceipt>,
    backup: Option<&Path>,
    slot: &SlotLocations,
    transition: Option<&CommandTransition>,
) -> Result<(), String> {
    if let Err(err) = fs::rename(staged, &slot.payload_dir) {
        let error = format!(
            "activate staged bundle {} at {}: {err}",
            staged.display(),
            slot.payload_dir.display()
        );
        return rollback_install(error, staged, receipt, old, backup, slot, false);
    }
    let transaction_states = if let Some(transition) = transition {
        match apply_transition(
            old.map(|old| (slot, old)),
            (slot, receipt),
            transition,
            &receipt.token,
        ) {
            Ok(states) => Some(states),
            Err(error) => {
                return rollback_install(error, staged, receipt, old, backup, slot, true);
            }
        }
    } else {
        None
    };
    if let Err(error) = write_receipt_atomic(slot, receipt) {
        let error = match (transition, transaction_states.as_deref()) {
            (Some(transition), Some(states)) => match transition.rollback(states, &receipt.token) {
                Ok(()) => error,
                Err(rollback) => format!("{error}; link rollback failed: {rollback}"),
            },
            _ => error,
        };
        return rollback_install(error, staged, receipt, old, backup, slot, true);
    }
    Ok(())
}

fn rollback_install(
    error: String,
    staged: &Path,
    receipt: &BundleReceipt,
    old: Option<&BundleReceipt>,
    backup: Option<&Path>,
    slot: &SlotLocations,
    activated: bool,
) -> Result<(), String> {
    let mut rollback_errors = Vec::new();
    let failed = if activated { &slot.payload_dir } else { staged };
    match path_entry_exists(failed) {
        Ok(true) => {
            if let Err(cleanup) = remove_owned_directory(failed, &receipt.token) {
                rollback_errors.push(cleanup);
            }
        }
        Ok(false) => {}
        Err(inspect) => rollback_errors.push(inspect),
    }
    if let (Some(old), Some(backup)) = (old, backup) {
        if let Err(err) = fs::rename(backup, &slot.payload_dir) {
            rollback_errors.push(format!(
                "restore previous bundle {} from {}: {err}",
                slot.payload_dir.display(),
                backup.display()
            ));
        } else if let Err(validation) = validate_owned_payload(&slot.payload_dir, &old.token) {
            rollback_errors.push(validation);
        }
    } else {
        cleanup_empty_new_slot(old, slot);
    }
    if rollback_errors.is_empty() {
        Err(error)
    } else {
        Err(format!(
            "{error}; rollback failed: {}",
            rollback_errors.join("; ")
        ))
    }
}

fn cleanup_empty_new_slot(old: Option<&BundleReceipt>, slot: &SlotLocations) {
    if old.is_none() {
        let _ = fs::remove_dir(&slot.slot_dir);
    }
}

fn staged_shape(source: &Path, platform: InstallPlatform) -> Result<BundleShape, String> {
    if platform.is_macos() && source.join("Contents/MacOS").is_dir() {
        if !source.join("Contents/MacOS/acacia-cli").is_file() {
            return Err(format!(
                "staged application is missing {}",
                source.join("Contents/MacOS/acacia-cli").display()
            ));
        }
        Ok(BundleShape::App)
    } else if source.join("bin/acacia").is_file() {
        Ok(BundleShape::Tree)
    } else {
        Err(format!(
            "staged bundle has no installable application or bin directory: {}",
            source.display()
        ))
    }
}

fn staged_commands(source: &Path, shape: BundleShape) -> Result<Vec<String>, String> {
    if shape == BundleShape::App {
        return Ok(vec!["acacia".to_string()]);
    }
    let commands = COMMANDS
        .iter()
        .filter(|name| source.join("bin").join(name).exists())
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    if !commands.iter().any(|command| command == "acacia") {
        return Err(format!(
            "staged bundle is missing {}",
            source.join("bin/acacia").display()
        ));
    }
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::dev_install::bundle_id::BundleId;

    fn stage(root: &Path, contents: &[u8]) -> PathBuf {
        let path = root.join("stage");
        fs::create_dir_all(path.join("bin")).unwrap();
        fs::write(path.join("bin/acacia"), contents).unwrap();
        path
    }

    #[test]
    fn installs_and_upgrades_multiple_inactive_slots() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let first = layout.slot(&BundleId::parse("first").unwrap());
        let second = layout.slot(&BundleId::parse("second").unwrap());
        let source = stage(&temp.path().join("initial"), b"one");

        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &first).unwrap();
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &second).unwrap();
        let update = stage(&temp.path().join("update"), b"two");
        install_bundle_slot(
            &update,
            "acacia-ui",
            InstallPlatform::Ubuntu,
            &layout,
            &first,
        )
        .unwrap();

        assert_eq!(
            fs::read(first.payload_dir.join("bin/acacia")).unwrap(),
            b"two"
        );
        assert_eq!(
            fs::read(second.payload_dir.join("bin/acacia")).unwrap(),
            b"one"
        );
        assert_eq!(
            read_optional_receipt(&first).unwrap().unwrap().selector,
            "acacia-ui"
        );
        assert_eq!(read_active(&layout).unwrap(), None);
        assert!(!layout.bin_dir.join("acacia").exists());
    }

    #[test]
    fn refuses_unowned_slot_and_preserves_it() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let slot = layout.slot(&BundleId::parse("dev").unwrap());
        fs::create_dir_all(&slot.slot_dir).unwrap();
        fs::write(slot.slot_dir.join("keep"), b"unowned").unwrap();
        let source = stage(temp.path(), b"cli");

        let error = install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot)
            .unwrap_err();

        assert!(error.contains("unowned bundle slot"));
        assert_eq!(fs::read(slot.slot_dir.join("keep")).unwrap(), b"unowned");
    }

    #[cfg(unix)]
    #[test]
    fn upgrading_active_slot_keeps_it_active_and_updates_commands() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let slot = layout.slot(&BundleId::parse("dev").unwrap());
        let initial = stage(&temp.path().join("initial"), b"old");
        install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
        crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu)
            .unwrap();
        let update = stage(&temp.path().join("update"), b"new");
        fs::write(update.join("bin/acacia-launcher"), b"launcher").unwrap();

        install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot).unwrap();

        assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
        assert_eq!(
            fs::read(slot.payload_dir.join("bin/acacia")).unwrap(),
            b"new"
        );
        assert_eq!(
            fs::read_link(layout.bin_dir.join("acacia-launcher")).unwrap(),
            slot.payload_dir.join("bin/acacia-launcher")
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_staging_preserves_the_active_slot() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let slot = layout.slot(&BundleId::parse("dev").unwrap());
        let initial = stage(&temp.path().join("initial"), b"old");
        install_bundle_slot(&initial, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
        crate::dev_install::activation::activate_bundle(&layout, &slot.id, InstallPlatform::Ubuntu)
            .unwrap();
        let update = stage(&temp.path().join("update"), b"new");
        let external = temp.path().join("external-directory");
        fs::create_dir(&external).unwrap();
        std::os::unix::fs::symlink(&external, update.join("directory-link")).unwrap();

        let error = install_bundle_slot(&update, "full", InstallPlatform::Ubuntu, &layout, &slot)
            .unwrap_err();

        assert!(error.contains("directory symlink"));
        assert_eq!(
            fs::read(slot.payload_dir.join("bin/acacia")).unwrap(),
            b"old"
        );
        assert_eq!(read_active(&layout).unwrap(), Some(slot.id.clone()));
        assert_eq!(
            fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
            slot.payload_dir.join("bin/acacia")
        );
    }
}
