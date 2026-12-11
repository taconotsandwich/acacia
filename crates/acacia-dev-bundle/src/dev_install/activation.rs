use crate::target_platform::BundleTargetPlatform;
use std::{collections::BTreeSet, fs};

use super::{
    InstallPlatform,
    bundle_id::BundleId,
    layout::{BundleLayout, NamedBundleLock, SlotLocations},
    links::{LinkSnapshot, LinkState, read_link_state, remove_link_if_target, replace_command_link, restore_links},
    metadata::{BundleReceipt, read_active, read_receipt, write_active_atomic},
    ownership::{transaction_token, validate_owned_payload},
};

pub(super) struct CommandTransition {
    snapshots: Vec<LinkSnapshot>,
}

pub(super) fn activate_bundle(layout: &BundleLayout, id: &BundleId, platform: InstallPlatform) -> Result<bool, String> {
    let _lock = NamedBundleLock::acquire(layout)?;
    layout.validate_paths()?;
    let new_slot = layout.slot(id);
    new_slot.validate_paths()?;
    let new_receipt = read_receipt(&new_slot)?;
    if new_receipt.platform != platform {
        return Err(format!(
            "bundle '{}' targets '{}' and cannot be activated on '{}'",
            id,
            new_receipt.platform.id(),
            platform.id()
        ));
    }
    validate_owned_payload(&new_slot.payload_dir, &new_receipt)?;
    let old_id = read_active(layout)?;
    if old_id.as_ref() == Some(id) {
        validate_active_links(layout, &new_slot, &new_receipt)?;
        register_slot_nuget_source(layout, &new_slot, &new_receipt)?;
        return Ok(false);
    }
    let old = old_id
        .as_ref()
        .map(|old_id| -> Result<(SlotLocations, BundleReceipt), String> {
            let slot = layout.slot(old_id);
            slot.validate_paths()?;
            let receipt = read_receipt(&slot)?;
            validate_owned_payload(&slot.payload_dir, &receipt)?;
            Ok((slot, receipt))
        })
        .transpose()?;
    fs::create_dir_all(&layout.bin_dir).map_err(|err| format!("create {}: {err}", layout.bin_dir.display()))?;
    layout.validate_paths()?;
    let transition = preflight_transition(
        layout,
        old.as_ref().map(|(slot, receipt)| (slot, receipt)),
        (&new_slot, &new_receipt),
    )?;
    let token = transaction_token();
    let transaction_states = apply_transition(
        old.as_ref().map(|(slot, receipt)| (slot, receipt)),
        (&new_slot, &new_receipt),
        &transition,
        &token,
    )?;
    if let Err(error) = write_active_atomic(layout, id, &token) {
        return match transition.rollback(&transaction_states, &token) {
            Ok(()) => Err(error),
            Err(rollback) => Err(format!("{error}; activation rollback failed: {rollback}")),
        };
    }
    register_slot_nuget_source(layout, &new_slot, &new_receipt)?;
    Ok(true)
}

pub(super) fn register_slot_nuget_source(
    layout: &BundleLayout,
    slot: &SlotLocations,
    receipt: &BundleReceipt,
) -> Result<(), String> {
    let Some(config_path) = &layout.nuget_config else {
        return Ok(());
    };
    let sdk_source = receipt.bundle(slot).dotnet_sdk_source_dir();
    if sdk_source.is_dir() {
        crate::nuget_source::register_nuget_source(
            config_path,
            layout.nuget_packages.as_deref(),
            &sdk_source,
            acacia_engine_identity::ENGINE_VERSION,
        )?;
    }
    Ok(())
}

pub(super) fn preflight_transition(
    layout: &BundleLayout,
    old: Option<(&SlotLocations, &BundleReceipt)>,
    new: (&SlotLocations, &BundleReceipt),
) -> Result<CommandTransition, String> {
    let names = old
        .into_iter()
        .flat_map(|(_, receipt)| receipt.commands.iter())
        .chain(new.1.commands.iter())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut snapshots = Vec::with_capacity(names.len());
    for name in names {
        let path = layout.bin_dir.join(&name);
        let state = read_link_state(&path)?;
        let old_target = old
            .filter(|(_, receipt)| receipt.commands.contains(&name))
            .map(|(slot, receipt)| receipt.command_target(slot, &name))
            .transpose()?;
        match (&state, &old_target) {
            (LinkState::Missing, _) => {}
            (LinkState::Symlink(actual), Some(expected)) if actual == expected => {}
            (LinkState::Symlink(actual), _) => {
                return Err(format!(
                    "refusing to replace unowned command symlink {} -> {}",
                    path.display(),
                    actual.display()
                ));
            }
            (LinkState::Other, _) => {
                return Err(format!(
                    "refusing to replace non-symlink command path {}",
                    path.display()
                ));
            }
        }
        snapshots.push(LinkSnapshot { name, path, state });
    }
    Ok(CommandTransition { snapshots })
}

pub(super) fn apply_transition(
    old: Option<(&SlotLocations, &BundleReceipt)>,
    new: (&SlotLocations, &BundleReceipt),
    transition: &CommandTransition,
    token: &str,
) -> Result<Vec<LinkState>, String> {
    let transaction_states = transition.transaction_states(old, new)?;
    for snapshot in &transition.snapshots {
        let result = if new.1.commands.contains(&snapshot.name) {
            replace_command_link(
                &snapshot.path,
                &new.1.command_target(new.0, &snapshot.name)?,
                token,
                &snapshot.state,
            )
        } else if let Some((slot, receipt)) = old.filter(|(_, receipt)| receipt.commands.contains(&snapshot.name)) {
            remove_link_if_target(&snapshot.path, &receipt.command_target(slot, &snapshot.name)?, token)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            return match transition.rollback(&transaction_states, token) {
                Ok(()) => Err(error),
                Err(rollback) => Err(format!("{error}; link rollback failed: {rollback}")),
            };
        }
    }
    Ok(transaction_states)
}

pub(super) fn preflight_deactivation(
    layout: &BundleLayout,
    old: (&SlotLocations, &BundleReceipt),
) -> Result<CommandTransition, String> {
    let mut snapshots = Vec::with_capacity(old.1.commands.len());
    for name in &old.1.commands {
        let path = layout.bin_dir.join(name);
        let state = read_link_state(&path)?;
        let expected = old.1.command_target(old.0, name)?;
        match &state {
            LinkState::Missing => {}
            LinkState::Symlink(actual) if actual == &expected => {}
            LinkState::Symlink(actual) => {
                return Err(format!(
                    "refusing to remove unowned command symlink {} -> {}",
                    path.display(),
                    actual.display()
                ));
            }
            LinkState::Other => {
                return Err(format!(
                    "refusing to remove non-symlink command path {}",
                    path.display()
                ));
            }
        }
        snapshots.push(LinkSnapshot {
            name: name.clone(),
            path,
            state,
        });
    }
    Ok(CommandTransition { snapshots })
}

pub(super) fn apply_deactivation(
    old: (&SlotLocations, &BundleReceipt),
    transition: &CommandTransition,
    token: &str,
) -> Result<Vec<LinkState>, String> {
    let transaction_states = vec![LinkState::Missing; transition.snapshots.len()];
    for snapshot in &transition.snapshots {
        let target = old.1.command_target(old.0, &snapshot.name)?;
        if let Err(error) = remove_link_if_target(&snapshot.path, &target, token) {
            return match transition.rollback(&transaction_states, token) {
                Ok(()) => Err(error),
                Err(rollback) => Err(format!("{error}; link rollback failed: {rollback}")),
            };
        }
    }
    Ok(transaction_states)
}

impl CommandTransition {
    pub(super) fn rollback(&self, transaction_states: &[LinkState], token: &str) -> Result<(), String> {
        restore_links(&self.snapshots, transaction_states, token)
    }

    fn transaction_states(
        &self,
        old: Option<(&SlotLocations, &BundleReceipt)>,
        new: (&SlotLocations, &BundleReceipt),
    ) -> Result<Vec<LinkState>, String> {
        self.snapshots
            .iter()
            .map(|snapshot| {
                if new.1.commands.contains(&snapshot.name) {
                    new.1.command_target(new.0, &snapshot.name).map(LinkState::Symlink)
                } else if old.is_some_and(|(_, receipt)| receipt.commands.contains(&snapshot.name)) {
                    Ok(LinkState::Missing)
                } else {
                    Ok(snapshot.state.clone())
                }
            })
            .collect()
    }
}

fn validate_active_links(layout: &BundleLayout, slot: &SlotLocations, receipt: &BundleReceipt) -> Result<(), String> {
    for name in &receipt.commands {
        let path = layout.bin_dir.join(name);
        let expected = receipt.command_target(slot, name)?;
        match read_link_state(&path)? {
            LinkState::Symlink(actual) if actual == expected => {}
            _ => {
                return Err(format!("active command link is inconsistent: {}", path.display()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/dev_install/activation/mod.rs"]
mod tests;
