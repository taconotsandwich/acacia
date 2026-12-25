use std::{fs, path::Path};

use crate::InstallError;

use super::{
    activation::{CommandTransition, apply_deactivation, preflight_deactivation},
    bundle_id::BundleId,
    layout::{BundleLayout, NamedBundleLock, SlotLocations},
    links::LinkState,
    metadata::{BundleReceipt, read_active, read_receipt, write_active_atomic},
    ownership::{remove_owned_directory, sibling_transaction_path, transaction_token, validate_owned_payload},
};

pub(super) fn uninstall_bundle_slot(layout: &BundleLayout, id: &BundleId) -> Result<bool, InstallError> {
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    let slot = layout.slot(id);
    slot.validate_paths()?;
    let receipt = read_receipt(&slot)?;
    validate_owned_payload(&slot.payload_dir, &receipt)?;
    let active = read_active(layout)?;
    let was_active = active.as_ref() == Some(id);
    let transition = was_active
        .then(|| preflight_deactivation(layout, (&slot, &receipt)))
        .transpose()?;
    let token = transaction_token();
    let trash = sibling_transaction_path(&slot.payload_dir, "remove", &token)?;
    fs::rename(&slot.payload_dir, &trash).map_err(|source| InstallError::IOTransfer {
        action: "prepare bundle removal",
        prep: "at",
        first: slot.payload_dir.clone(),
        second: trash.clone(),
        source,
    })?;
    if let Err(error) = validate_owned_payload(&trash, &receipt) {
        return restore_payload_error(error, &trash, &slot);
    }
    let transaction_states = if let Some(transition) = &transition {
        match apply_deactivation((&slot, &receipt), transition, &token) {
            Ok(states) => Some(states),
            Err(error) => {
                return rollback(
                    error,
                    UninstallRollback {
                        trash: &trash,
                        slot: &slot,
                        receipt: &receipt,
                        layout,
                        transaction_states: None,
                        transition: Some(transition),
                        restore_active: None,
                        token: &token,
                    },
                );
            }
        }
    } else {
        None
    };
    if was_active
        && let Err(error) = fs::remove_file(&layout.active_path).map_err(|source| InstallError::IO {
            action: "remove active bundle state",
            path: layout.active_path.clone(),
            source,
        })
    {
        return rollback(
            error,
            UninstallRollback {
                trash: &trash,
                slot: &slot,
                receipt: &receipt,
                layout,
                transaction_states: transaction_states.as_deref(),
                transition: transition.as_ref(),
                restore_active: None,
                token: &token,
            },
        );
    }
    if let Err(error) = fs::remove_file(&slot.receipt_path).map_err(|source| InstallError::IO {
        action: "remove bundle receipt",
        path: slot.receipt_path.clone(),
        source,
    }) {
        return rollback(
            error,
            UninstallRollback {
                trash: &trash,
                slot: &slot,
                receipt: &receipt,
                layout,
                transaction_states: transaction_states.as_deref(),
                transition: transition.as_ref(),
                restore_active: was_active.then_some(id),
                token: &token,
            },
        );
    }
    if was_active && let Some(config_path) = &layout.nuget_config {
        let sdk_source = receipt.bundle(&slot).dotnet_sdk_source_dir();
        crate::nuget_source::unregister_nuget_source_if_matching(
            config_path,
            layout.nuget_packages.as_deref(),
            &sdk_source,
        )?;
    }
    if let Err(error) = remove_owned_directory(&trash, &receipt) {
        eprintln!(
            "warning: uninstalled bundle but could not remove retired payload {}: {error}",
            trash.display()
        );
        return Ok(was_active);
    }
    if let Err(err) = fs::remove_dir(&slot.slot_dir) {
        eprintln!(
            "warning: uninstalled bundle but could not remove empty slot {}: {err}",
            slot.slot_dir.display()
        );
    }
    Ok(was_active)
}

struct UninstallRollback<'a> {
    trash: &'a Path,
    slot: &'a SlotLocations,
    receipt: &'a BundleReceipt,
    layout: &'a BundleLayout,
    transaction_states: Option<&'a [LinkState]>,
    transition: Option<&'a CommandTransition>,
    restore_active: Option<&'a BundleId>,
    token: &'a str,
}

fn rollback(error: InstallError, rollback: UninstallRollback<'_>) -> Result<bool, InstallError> {
    let UninstallRollback {
        trash,
        slot,
        receipt,
        layout,
        transaction_states,
        transition,
        restore_active,
        token,
    } = rollback;
    let mut errors = Vec::new();
    let payload_ready = match fs::rename(trash, &slot.payload_dir) {
        Ok(()) => match validate_owned_payload(&slot.payload_dir, receipt) {
            Ok(()) => true,
            Err(err) => {
                errors.push(err);
                false
            }
        },
        Err(source) => {
            errors.push(InstallError::IOTransfer {
                action: "restore bundle payload",
                prep: "from",
                first: slot.payload_dir.clone(),
                second: trash.to_path_buf(),
                source,
            });
            false
        }
    };
    if payload_ready {
        if let (Some(states), Some(transition)) = (transaction_states, transition)
            && let Err(err) = transition.rollback(states, token)
        {
            errors.push(err);
        }
        if let Some(id) = restore_active
            && let Err(err) = write_active_atomic(layout, id, token)
        {
            errors.push(err);
        }
    }
    if errors.is_empty() {
        Err(error)
    } else {
        Err(InstallError::RollbackFailed {
            label: "uninstall rollback failed",
            primary: Box::new(error),
            rollback_errors: errors,
            preserved_dir: None,
        })
    }
}

fn restore_payload_error(error: InstallError, trash: &Path, slot: &SlotLocations) -> Result<bool, InstallError> {
    match fs::rename(trash, &slot.payload_dir) {
        Ok(()) => Err(InstallError::OwnershipChangedDuringUninstall {
            source: Box::new(error),
            rollback: None,
        }),
        Err(rollback) => Err(InstallError::OwnershipChangedDuringUninstall {
            source: Box::new(error),
            rollback: Some(rollback),
        }),
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/dev_install/slot_uninstall/mod.rs"]
mod tests;
