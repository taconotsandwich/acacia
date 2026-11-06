use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_paths::install::{Bundle, Tool};

use crate::install_copy::copy_path_following_file_links;

use super::{
    InstallPlatform,
    activation::{CommandTransition, apply_transition, preflight_transition},
    layout::{BundleLayout, NamedBundleLock, SlotLocations},
    metadata::{
        BundleReceipt, BundleShape, COMMANDS, read_active, read_optional_receipt,
        write_receipt_atomic,
    },
    ownership::{
        path_entry_exists, remove_owned_directory, sibling_transaction_path, transaction_token,
        validate_owned_payload, write_owner,
    },
};

pub(super) fn install_bundle_slot(
    source: &Path,
    selector: &str,
    platform: InstallPlatform,
    layout: &BundleLayout,
    slot: &SlotLocations,
    seal_app: impl FnOnce(&Path) -> Result<(), String>,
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
    // The copy holds real files where the staged application links them, so
    // only the copy can be sealed, and its seal covers the ownership marker.
    if let Err(error) = copy_path_following_file_links(source, &staged)
        .and_then(|()| write_owner(&staged, &receipt))
        .and_then(|()| match shape {
            BundleShape::App => seal_app(&staged),
            BundleShape::Tree => Ok(()),
        })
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
            let _ = remove_owned_directory(&staged, &receipt);
            return Err(error);
        }
    }
    activate_staged(
        &staged,
        &receipt,
        old.as_ref(),
        backup.as_deref(),
        slot,
        transition.as_ref(),
    )?;
    if let (Some(backup), Some(old)) = (backup, old.as_ref()) {
        if let Err(err) = remove_owned_directory(&backup, old) {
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
            validate_owned_payload(&slot.payload_dir, receipt)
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
            if let Err(cleanup) = remove_owned_directory(failed, receipt) {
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
        } else if let Err(validation) = validate_owned_payload(&slot.payload_dir, old) {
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
        let cli = Bundle::macos(source.join("Contents")).tool(Tool::Cli);
        if !cli.is_file() {
            return Err(format!("staged application is missing {}", cli.display()));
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
#[path = "../tests/dev_install/slot_install/mod.rs"]
mod tests;
