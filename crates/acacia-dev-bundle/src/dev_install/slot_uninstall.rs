use std::{fs, path::Path};

use super::{
    activation::{apply_deactivation, preflight_deactivation, CommandTransition},
    bundle_id::BundleId,
    layout::{BundleLayout, NamedBundleLock, SlotLocations},
    links::LinkState,
    metadata::{read_active, read_receipt, write_active_atomic, BundleReceipt},
    ownership::{
        remove_owned_directory, sibling_transaction_path, transaction_token, validate_owned_payload,
    },
};

pub(super) fn uninstall_bundle_slot(layout: &BundleLayout, id: &BundleId) -> Result<bool, String> {
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    let slot = layout.slot(id);
    slot.validate_paths()?;
    let receipt = read_receipt(&slot)?;
    validate_owned_payload(&slot.payload_dir, &receipt.token)?;
    let active = read_active(layout)?;
    let was_active = active.as_ref() == Some(id);
    let transition = was_active
        .then(|| preflight_deactivation(layout, (&slot, &receipt)))
        .transpose()?;
    let token = transaction_token();
    let trash = sibling_transaction_path(&slot.payload_dir, "remove", &token)?;
    fs::rename(&slot.payload_dir, &trash).map_err(|err| {
        format!(
            "prepare bundle removal {} at {}: {err}",
            slot.payload_dir.display(),
            trash.display()
        )
    })?;
    if let Err(error) = validate_owned_payload(&trash, &receipt.token) {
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
    if was_active {
        if let Err(error) = fs::remove_file(&layout.active_path).map_err(|err| {
            format!(
                "remove active bundle state {}: {err}",
                layout.active_path.display()
            )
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
                    restore_active: None,
                    token: &token,
                },
            );
        }
    }
    if let Err(error) = fs::remove_file(&slot.receipt_path).map_err(|err| {
        format!(
            "remove bundle receipt {}: {err}",
            slot.receipt_path.display()
        )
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
    if let Err(error) = remove_owned_directory(&trash, &receipt.token) {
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

fn rollback(error: String, rollback: UninstallRollback<'_>) -> Result<bool, String> {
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
        Ok(()) => match validate_owned_payload(&slot.payload_dir, &receipt.token) {
            Ok(()) => true,
            Err(err) => {
                errors.push(err);
                false
            }
        },
        Err(err) => {
            errors.push(format!(
                "restore bundle payload {} from {}: {err}",
                slot.payload_dir.display(),
                trash.display()
            ));
            false
        }
    };
    if payload_ready {
        if let (Some(states), Some(transition)) = (transaction_states, transition) {
            if let Err(err) = transition.rollback(states, token) {
                errors.push(err);
            }
        }
        if let Some(id) = restore_active {
            if let Err(err) = write_active_atomic(layout, id, token) {
                errors.push(err);
            }
        }
    }
    if errors.is_empty() {
        Err(error)
    } else {
        Err(format!(
            "{error}; uninstall rollback failed: {}",
            errors.join("; ")
        ))
    }
}

fn restore_payload_error(
    error: String,
    trash: &Path,
    slot: &SlotLocations,
) -> Result<bool, String> {
    match fs::rename(trash, &slot.payload_dir) {
        Ok(()) => Err(format!(
            "bundle ownership changed during uninstall: {error}"
        )),
        Err(rollback) => Err(format!(
            "bundle ownership changed during uninstall: {error}; rollback failed: {rollback}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;
    use crate::dev_install::{
        activation::activate_bundle, metadata::read_active, slot_install::install_bundle_slot,
        InstallPlatform,
    };

    fn stage(root: &Path, contents: &[u8]) -> std::path::PathBuf {
        let stage = root.join("stage");
        fs::create_dir_all(stage.join("bin")).unwrap();
        fs::write(stage.join("bin/acacia"), contents).unwrap();
        stage
    }

    #[cfg(unix)]
    #[test]
    fn removes_inactive_then_active_slot_without_selecting_another() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let first = layout.slot(&BundleId::parse("first").unwrap());
        let second = layout.slot(&BundleId::parse("second").unwrap());
        let source = stage(temp.path(), b"cli");
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &first).unwrap();
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &second).unwrap();
        activate_bundle(&layout, &first.id, InstallPlatform::Ubuntu).unwrap();

        assert!(!uninstall_bundle_slot(&layout, &second.id).unwrap());
        assert_eq!(read_active(&layout).unwrap(), Some(first.id.clone()));
        assert_eq!(
            fs::read_link(layout.bin_dir.join("acacia")).unwrap(),
            first.payload_dir.join("bin/acacia")
        );
        assert!(uninstall_bundle_slot(&layout, &first.id).unwrap());

        assert_eq!(read_active(&layout).unwrap(), None);
        assert!(!layout.bin_dir.join("acacia").exists());
        assert!(!first.slot_dir.exists());
        assert!(!second.slot_dir.exists());
    }

    #[cfg(unix)]
    #[test]
    fn mismatched_owner_blocks_removal() {
        let temp = tempfile::tempdir().unwrap();
        let layout = BundleLayout::resolve(Some(&temp.path().join("prefix")), None).unwrap();
        let slot = layout.slot(&BundleId::parse("dev").unwrap());
        let source = stage(temp.path(), b"cli");
        install_bundle_slot(&source, "core", InstallPlatform::Ubuntu, &layout, &slot).unwrap();
        fs::write(
            slot.payload_dir
                .join(super::super::metadata::BUNDLE_OWNER_FILE),
            b"other\n",
        )
        .unwrap();

        let error = uninstall_bundle_slot(&layout, &slot.id).unwrap_err();

        assert!(error.contains("ownership receipt does not match"));
        assert!(slot.payload_dir.exists());
        assert!(slot.receipt_path.exists());
    }
}
