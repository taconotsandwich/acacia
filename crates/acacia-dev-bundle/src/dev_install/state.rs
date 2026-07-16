use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    copy::copy_path_following_file_links,
    links::{
        read_link_state, remove_link_if_target, replace_command_link, restore_links, LinkSnapshot,
        LinkState,
    },
    receipt::{
        read_optional_receipt, write_receipt_atomic, InstallReceipt, InstallShape, COMMANDS,
        INSTALL_MARKER_FILE,
    },
    InstallLocations, InstallLock, InstallPlatform,
};

struct InstallRollbackPaths<'a> {
    staged: &'a Path,
    destination: &'a Path,
    old_payload: Option<&'a Path>,
    backup: Option<&'a Path>,
}

pub(super) fn install_staged_bundle(
    source: &Path,
    platform: InstallPlatform,
    locations: &InstallLocations,
) -> Result<PathBuf, String> {
    let shape = staged_shape(source, platform)?;
    let commands = staged_commands(source, shape)?;
    let _lock = InstallLock::acquire(&locations.prefix)?;
    locations.validate_managed_paths()?;
    let old_receipt = read_optional_receipt(&locations.receipt_path)?;
    if let Some(old) = &old_receipt {
        if old.platform != platform {
            return Err(format!(
                "an Acacia development install for '{}' already owns this prefix; run just uninstall first",
                old.platform.id()
            ));
        }
        validate_owned_payload(old, locations)?;
    }

    let token = install_token();
    let receipt = InstallReceipt {
        platform,
        shape,
        token,
        commands,
    };
    preflight_payloads(old_receipt.as_ref(), &receipt, locations)?;
    let snapshots = preflight_links(old_receipt.as_ref(), &receipt, locations)?;
    let old_payload = old_receipt
        .as_ref()
        .map(|old| old.payload_path(locations).map(Path::to_path_buf))
        .transpose()?;
    let backup = old_payload
        .as_ref()
        .map(|path| sibling_transaction_path(path, "backup", &receipt.token))
        .transpose()?;
    fs::create_dir_all(&locations.tree_root)
        .map_err(|err| format!("create {}: {err}", locations.tree_root.display()))?;
    fs::create_dir_all(&locations.bin_dir)
        .map_err(|err| format!("create {}: {err}", locations.bin_dir.display()))?;
    locations.validate_managed_paths()?;

    let destination = receipt.payload_path(locations)?.to_path_buf();
    let destination_parent = destination
        .parent()
        .ok_or_else(|| format!("install path has no parent: {}", destination.display()))?;
    fs::create_dir_all(destination_parent)
        .map_err(|err| format!("create {}: {err}", destination_parent.display()))?;
    let staged = sibling_transaction_path(&destination, "stage", &receipt.token)?;
    if let Err(error) = copy_path_following_file_links(source, &staged)
        .and_then(|()| write_install_marker(&staged, &receipt.token))
    {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }

    if let (Some(old_payload), Some(backup)) = (&old_payload, &backup) {
        if let Err(err) = fs::rename(old_payload, backup) {
            let error = format!(
                "move previous install {} to {}: {err}",
                old_payload.display(),
                backup.display()
            );
            return match remove_owned_directory(&staged, &receipt.token) {
                Ok(()) => Err(error),
                Err(cleanup_error) => Err(format!("{error}; cleanup failed: {cleanup_error}")),
            };
        }
    }

    let mut destination_activated = false;
    let activation = match fs::rename(&staged, &destination) {
        Ok(()) => {
            destination_activated = true;
            activate_install(old_receipt.as_ref(), &receipt, locations, &snapshots)
        }
        Err(err) => Err(format!(
            "activate staged install {} at {}: {err}",
            staged.display(),
            destination.display()
        )),
    };
    if let Err(error) = activation {
        let paths = InstallRollbackPaths {
            staged: &staged,
            destination: &destination,
            old_payload: old_payload.as_deref(),
            backup: backup.as_deref(),
        };
        let rollback = rollback_install(
            &paths,
            destination_activated,
            &receipt,
            old_receipt.as_ref(),
            locations,
            &snapshots,
        );
        return match rollback {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(format!("{error}; rollback failed: {rollback_error}")),
        };
    }

    if let (Some(backup), Some(old_receipt)) = (backup, old_receipt.as_ref()) {
        if let Err(err) = remove_owned_directory(&backup, &old_receipt.token) {
            eprintln!(
                "warning: installed successfully but could not remove backup {}: {err}",
                backup.display()
            );
        }
    }
    Ok(destination)
}

fn staged_shape(source: &Path, platform: InstallPlatform) -> Result<InstallShape, String> {
    if platform.is_macos() && source.join("Contents/MacOS").is_dir() {
        if !source.join("Contents/MacOS/acacia-cli").is_file() {
            return Err(format!(
                "staged application is missing {}",
                source.join("Contents/MacOS/acacia-cli").display()
            ));
        }
        Ok(InstallShape::App)
    } else if source.join("bin/acacia").is_file() {
        Ok(InstallShape::Tree)
    } else {
        Err(format!(
            "staged bundle has no installable application or bin directory: {}",
            source.display()
        ))
    }
}

fn staged_commands(source: &Path, shape: InstallShape) -> Result<Vec<String>, String> {
    if shape == InstallShape::App {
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

fn preflight_payloads(
    old: Option<&InstallReceipt>,
    new: &InstallReceipt,
    locations: &InstallLocations,
) -> Result<(), String> {
    let new_payload = new.payload_path(locations)?;
    let old_payload = old
        .map(|receipt| receipt.payload_path(locations))
        .transpose()?;
    for candidate in canonical_payloads(locations) {
        if !path_entry_exists(&candidate)? {
            continue;
        }
        if old_payload == Some(candidate.as_path()) {
            continue;
        }
        return Err(format!(
            "refusing to replace unowned install payload {}",
            candidate.display()
        ));
    }
    if path_entry_exists(new_payload)? && old_payload != Some(new_payload) {
        return Err(format!(
            "refusing to replace unowned install payload {}",
            new_payload.display()
        ));
    }
    Ok(())
}

fn canonical_payloads(locations: &InstallLocations) -> Vec<PathBuf> {
    let mut paths = vec![locations.tree_dir.clone()];
    if let Some(app) = &locations.app_dir {
        paths.push(app.clone());
    }
    paths
}

fn preflight_links(
    old: Option<&InstallReceipt>,
    new: &InstallReceipt,
    locations: &InstallLocations,
) -> Result<Vec<LinkSnapshot>, String> {
    let names = old
        .into_iter()
        .flat_map(|receipt| receipt.commands.iter())
        .chain(new.commands.iter())
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut snapshots = Vec::with_capacity(names.len());
    for name in names {
        let path = locations.bin_dir.join(&name);
        let state = read_link_state(&path)?;
        if new.commands.contains(&name) {
            match &state {
                LinkState::Missing => {}
                LinkState::Symlink(target) => {
                    let old_target = old
                        .filter(|receipt| receipt.commands.contains(&name))
                        .map(|receipt| receipt.command_target(locations, &name))
                        .transpose()?;
                    if old_target.as_ref() != Some(target) {
                        return Err(format!(
                            "refusing to replace unowned command symlink {} -> {}",
                            path.display(),
                            target.display()
                        ));
                    }
                }
                LinkState::Other => {
                    return Err(format!(
                        "refusing to replace non-symlink command path {}",
                        path.display()
                    ));
                }
            }
        }
        snapshots.push(LinkSnapshot { name, path, state });
    }
    Ok(snapshots)
}

fn activate_install(
    old: Option<&InstallReceipt>,
    new: &InstallReceipt,
    locations: &InstallLocations,
    snapshots: &[LinkSnapshot],
) -> Result<(), String> {
    for snapshot in snapshots {
        if new.commands.contains(&snapshot.name) {
            replace_command_link(
                &snapshot.path,
                &new.command_target(locations, &snapshot.name)?,
                &new.token,
                &snapshot.state,
            )?;
        } else if let Some(old) = old.filter(|receipt| receipt.commands.contains(&snapshot.name)) {
            remove_link_if_target(
                &snapshot.path,
                &old.command_target(locations, &snapshot.name)?,
                &new.token,
            )?;
        }
    }
    write_receipt_atomic(&locations.receipt_path, new)
}

fn rollback_install(
    paths: &InstallRollbackPaths<'_>,
    destination_activated: bool,
    new_receipt: &InstallReceipt,
    old_receipt: Option<&InstallReceipt>,
    locations: &InstallLocations,
    snapshots: &[LinkSnapshot],
) -> Result<(), String> {
    let mut errors = Vec::new();
    if !destination_activated {
        if let Err(error) = remove_owned_directory(paths.staged, &new_receipt.token) {
            errors.push(error);
        }
        match (old_receipt, paths.old_payload, paths.backup) {
            (Some(old_receipt), Some(old_payload), Some(backup)) => {
                if let Err(error) =
                    restore_previous_payload(old_receipt, old_payload, backup, locations)
                {
                    errors.push(error);
                }
            }
            (None, None, None) => {}
            _ => errors.push("previous install rollback state is incomplete".to_string()),
        }
        return finish_rollback(errors);
    }

    let destination_removed = match remove_owned_directory(paths.destination, &new_receipt.token) {
        Ok(()) => true,
        Err(error) => {
            errors.push(error);
            false
        }
    };
    let previous_ready = match (old_receipt, paths.old_payload, paths.backup) {
        (Some(old_receipt), Some(old_payload), Some(backup)) => {
            if destination_removed || old_payload != paths.destination {
                match restore_previous_payload(old_receipt, old_payload, backup, locations) {
                    Ok(()) => true,
                    Err(error) => {
                        errors.push(error);
                        false
                    }
                }
            } else {
                errors.push(format!(
                    "could not restore previous install {} while the failed replacement remains",
                    old_payload.display()
                ));
                false
            }
        }
        (None, None, None) => true,
        _ => {
            errors.push("previous install rollback state is incomplete".to_string());
            false
        }
    };
    if previous_ready {
        match install_transaction_link_states(old_receipt, new_receipt, locations, snapshots) {
            Ok(transaction_states) => {
                if let Err(error) =
                    restore_links(snapshots, &transaction_states, &new_receipt.token)
                {
                    errors.push(error);
                }
            }
            Err(error) => errors.push(error),
        }
    }
    finish_rollback(errors)
}

fn install_transaction_link_states(
    old: Option<&InstallReceipt>,
    new: &InstallReceipt,
    locations: &InstallLocations,
    snapshots: &[LinkSnapshot],
) -> Result<Vec<LinkState>, String> {
    snapshots
        .iter()
        .map(|snapshot| {
            if new.commands.contains(&snapshot.name) {
                new.command_target(locations, &snapshot.name)
                    .map(LinkState::Symlink)
            } else if old.is_some_and(|receipt| receipt.commands.contains(&snapshot.name)) {
                Ok(LinkState::Missing)
            } else {
                Ok(snapshot.state.clone())
            }
        })
        .collect()
}

fn restore_previous_payload(
    receipt: &InstallReceipt,
    payload: &Path,
    backup: &Path,
    locations: &InstallLocations,
) -> Result<(), String> {
    if path_entry_exists(payload)? {
        return Err(format!(
            "refusing to replace a path while restoring previous install {}",
            payload.display()
        ));
    }
    fs::rename(backup, payload).map_err(|err| {
        format!(
            "restore previous install {} from {}: {err}",
            payload.display(),
            backup.display()
        )
    })?;
    validate_owned_payload(receipt, locations)
}

fn finish_rollback(errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
pub(super) fn uninstall_recorded(
    receipt: &InstallReceipt,
    locations: &InstallLocations,
) -> Result<(), String> {
    let _lock = InstallLock::acquire(&locations.prefix)?;
    uninstall_recorded_locked(receipt, locations)
}

pub(super) fn uninstall_recorded_locked(
    receipt: &InstallReceipt,
    locations: &InstallLocations,
) -> Result<(), String> {
    locations.validate_managed_paths()?;
    validate_owned_payload(receipt, locations)?;
    let snapshots = receipt
        .commands
        .iter()
        .map(|name| {
            let path = locations.bin_dir.join(name);
            Ok(LinkSnapshot {
                name: name.clone(),
                state: read_link_state(&path)?,
                path,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let payload = receipt.payload_path(locations)?.to_path_buf();
    let trash = sibling_transaction_path(&payload, "remove", &receipt.token)?;
    fs::rename(&payload, &trash).map_err(|err| {
        format!(
            "prepare install removal {} at {}: {err}",
            payload.display(),
            trash.display()
        )
    })?;
    if let Err(error) = validate_payload_token(&trash, &receipt.token) {
        return match fs::rename(&trash, &payload) {
            Ok(()) => Err(format!(
                "recorded install ownership changed during uninstall: {error}"
            )),
            Err(rollback_error) => Err(format!(
                "recorded install ownership changed during uninstall: {error}; rollback failed restoring {}: {rollback_error}",
                payload.display()
            )),
        };
    }
    if let Err(error) = fs::remove_file(&locations.receipt_path)
        .map_err(|err| format!("remove receipt {}: {err}", locations.receipt_path.display()))
    {
        return match fs::rename(&trash, &payload) {
            Ok(()) => Err(error),
            Err(rollback_error) => Err(format!(
                "{error}; rollback failed restoring {}: {rollback_error}",
                payload.display()
            )),
        };
    }
    for snapshot in &snapshots {
        let target = receipt.command_target(locations, &snapshot.name)?;
        if let Err(error) = remove_link_if_target(&snapshot.path, &target, &receipt.token) {
            if let Err(restore_error) =
                rollback_uninstall(&trash, &payload, receipt, locations, &snapshots)
            {
                return Err(format!("{error}; rollback failed: {restore_error}"));
            }
            return Err(error);
        }
    }
    if let Err(removal_error) = remove_owned_directory(&trash, &receipt.token) {
        eprintln!(
            "warning: uninstalled successfully but could not remove retired payload {}: {removal_error}",
            trash.display()
        );
    }
    Ok(())
}

fn rollback_uninstall(
    trash: &Path,
    payload: &Path,
    receipt: &InstallReceipt,
    locations: &InstallLocations,
    snapshots: &[LinkSnapshot],
) -> Result<(), String> {
    fs::rename(trash, payload).map_err(|err| {
        format!(
            "restore removed payload {} from {}: {err}",
            payload.display(),
            trash.display()
        )
    })?;
    validate_payload_token(payload, &receipt.token)?;
    let mut errors = Vec::new();
    if let Err(error) = write_receipt_atomic(&locations.receipt_path, receipt) {
        errors.push(error);
    }
    let transaction_states = vec![LinkState::Missing; snapshots.len()];
    if let Err(error) = restore_links(snapshots, &transaction_states, &receipt.token) {
        errors.push(error);
    }
    finish_rollback(errors)
}

fn validate_owned_payload(
    receipt: &InstallReceipt,
    locations: &InstallLocations,
) -> Result<(), String> {
    let payload = receipt.payload_path(locations)?;
    validate_payload_token(payload, &receipt.token)
}

fn validate_payload_token(payload: &Path, expected_token: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(payload)
        .map_err(|err| format!("inspect recorded install {}: {err}", payload.display()))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "recorded install payload is not an owned directory: {}",
            payload.display()
        ));
    }
    let marker = payload.join(INSTALL_MARKER_FILE);
    let marker_metadata = fs::symlink_metadata(&marker)
        .map_err(|err| format!("inspect ownership marker {}: {err}", marker.display()))?;
    if !marker_metadata.is_file() || marker_metadata.file_type().is_symlink() {
        return Err(format!(
            "refusing to remove unowned install payload {}; ownership marker is not a regular file",
            payload.display()
        ));
    }
    let token = fs::read_to_string(&marker)
        .map_err(|err| format!("read ownership marker {}: {err}", marker.display()))?;
    if token.trim_end() != expected_token {
        return Err(format!(
            "refusing to remove unowned install payload {}; ownership receipt does not match",
            payload.display()
        ));
    }
    Ok(())
}

fn remove_owned_directory(path: &Path, token: &str) -> Result<(), String> {
    validate_payload_token(path, token)?;
    fs::remove_dir_all(path)
        .map_err(|err| format!("remove failed install {}: {err}", path.display()))
}

fn install_token() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{timestamp}", std::process::id())
}

fn sibling_transaction_path(path: &Path, kind: &str, token: &str) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("install path has no parent: {}", path.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("install path has no valid name: {}", path.display()))?;
    let candidate = parent.join(format!(".{name}.{kind}-{token}"));
    if path_entry_exists(&candidate)? {
        return Err(format!(
            "stale install transaction path exists: {}",
            candidate.display()
        ));
    }
    Ok(candidate)
}

fn write_install_marker(path: &Path, token: &str) -> Result<(), String> {
    let marker = path.join(INSTALL_MARKER_FILE);
    fs::write(&marker, format!("{token}\n"))
        .map_err(|err| format!("write ownership marker {}: {err}", marker.display()))
}

fn path_entry_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(format!("inspect {}: {err}", path.display())),
    }
}
