use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_paths::install::Tool;

use crate::{
    BundleError, InstallError,
    dev_install::{
        LinkState, create_symlink, path_entry_exists, read_link_state, sibling_transaction_path, transaction_token,
    },
    install_copy::copy_path_following_file_links,
};

use super::layout::{Layout, Receipt};

/// Install `source` and return the command link it now owns.
pub(super) fn install(
    source: &Path,
    layout: &Layout,
    sign: impl FnOnce(&Path) -> Result<(), BundleError>,
) -> Result<Option<PathBuf>, BundleError> {
    layout.installed()?;
    let launcher = layout.bundle_at(source).tool(Tool::Launcher);
    if !launcher.is_file() {
        return Err(InstallError::MissingStagedArtifact {
            label: "application bundle is missing",
            path: launcher,
        }
        .into());
    }
    let mut transaction = Transaction::new(layout)?;
    let staged = transaction.directory.join(layout.payload.file_name().unwrap());
    copy_path_following_file_links(source, &staged)?;
    sign(&staged)?;
    let desktop = layout.desktop_contents();
    let mime = layout.mime_contents();
    transaction.replace(&layout.payload, Some(staged.clone()));
    if let (Some(path), Some(contents)) = (&layout.desktop, &desktop) {
        transaction.write(path, contents)?;
    }
    if let (Some(path), Some(contents)) = (&layout.mime, &mime) {
        transaction.write(path, contents)?;
    }
    let command = link_command(layout, &mut transaction)?;
    let receipt = Receipt::for_directory(&staged, desktop, mime, command.clone())?;
    transaction.write(&layout.receipt, &receipt.text())?;
    if let Some(cache) = &layout.cache
        && !path_entry_exists(cache)?
    {
        let empty = transaction.directory.join("cache");
        fs::create_dir(&empty).map_err(|source| InstallError::IO {
            action: "create",
            path: empty.clone(),
            source,
        })?;
        transaction.replace(cache, Some(empty));
    }
    layout.installed()?;
    transaction.commit()?;
    if let Some(config_path) = &layout.nuget_config {
        let sdk_source = layout.bundle_at(&layout.payload).dotnet_sdk_source_dir();
        if sdk_source.is_dir() {
            crate::nuget_source::register_nuget_source(
                config_path,
                layout.nuget_packages.as_deref(),
                &sdk_source,
                acacia_engine_identity::ENGINE_VERSION,
            )?;
        }
    }
    Ok(command)
}

/// Link the installed CLI for the user's shell unless something else holds
/// the path; a link that already points at it is kept as this install's.
fn link_command(layout: &Layout, transaction: &mut Transaction) -> Result<Option<PathBuf>, InstallError> {
    let Some(path) = &layout.command else {
        return Ok(None);
    };
    let target = layout.command_target();
    match read_link_state(path)? {
        LinkState::Missing => {
            let parent = path.parent().unwrap();
            fs::create_dir_all(parent).map_err(|source| InstallError::IO {
                action: "create",
                path: parent.to_path_buf(),
                source,
            })?;
            transaction.link(path, &target);
        }
        LinkState::Symlink(actual) if actual == target => {}
        _ => {
            eprintln!(
                "left {} as it is; link it to {} to run the installed CLI",
                path.display(),
                target.display()
            );
            return Ok(None);
        }
    }
    Ok(Some(path.clone()))
}

pub(super) fn uninstall(layout: &Layout) -> Result<bool, InstallError> {
    let Some(receipt) = layout.installed()? else {
        return Ok(false);
    };
    let mut transaction = Transaction::new(layout)?;
    transaction.replace(&layout.payload, None);
    for path in [&layout.desktop, &layout.mime, &layout.cache].into_iter().flatten() {
        if path_entry_exists(path)? {
            transaction.replace(path, None);
        }
    }
    if let Some(path) = &receipt.command {
        let target = layout.command_target();
        match read_link_state(path)? {
            LinkState::Symlink(actual) if actual == target => transaction.unlink(path, &target),
            LinkState::Missing => {}
            _ => eprintln!("left {} as it is; it no longer links to this install", path.display()),
        }
    }
    transaction.replace(&layout.receipt, None);
    transaction.commit()?;
    if let Some(config_path) = &layout.nuget_config {
        let sdk_source = layout.bundle_at(&layout.payload).dotnet_sdk_source_dir();
        crate::nuget_source::unregister_nuget_source_if_matching(
            config_path,
            layout.nuget_packages.as_deref(),
            &sdk_source,
        )?;
    }
    Ok(true)
}

enum Action {
    /// Move the staged entry into place, or only remove the destination;
    /// what was there is kept as a backup until commit.
    Replace(Option<PathBuf>),
    /// Create a link to the target. Creation fails if anything is at the
    /// destination, so nothing is ever replaced.
    Link(PathBuf),
    /// Remove the destination while it is a link to the target.
    Unlink(PathBuf),
}

struct Change {
    destination: PathBuf,
    action: Action,
    backup: Option<PathBuf>,
    applied: bool,
}

pub(super) struct Transaction {
    directory: PathBuf,
    changes: Vec<Change>,
    preserve: bool,
}

impl Transaction {
    fn new(layout: &Layout) -> Result<Self, InstallError> {
        layout.validate()?;
        let directory = sibling_transaction_path(&layout.payload, "transaction", &transaction_token())?;
        fs::create_dir(&directory).map_err(|source| InstallError::IO {
            action: "create",
            path: directory.clone(),
            source,
        })?;
        Ok(Self {
            directory,
            changes: Vec::new(),
            preserve: false,
        })
    }

    fn push(&mut self, destination: &Path, action: Action) {
        self.changes.push(Change {
            destination: destination.to_path_buf(),
            action,
            backup: None,
            applied: false,
        });
    }

    fn replace(&mut self, destination: &Path, staged: Option<PathBuf>) {
        self.push(destination, Action::Replace(staged));
    }

    fn link(&mut self, destination: &Path, target: &Path) {
        self.push(destination, Action::Link(target.to_path_buf()));
    }

    fn unlink(&mut self, destination: &Path, target: &Path) {
        self.push(destination, Action::Unlink(target.to_path_buf()));
    }

    fn write(&mut self, destination: &Path, contents: &str) -> Result<(), InstallError> {
        fs::create_dir_all(destination.parent().unwrap()).map_err(|source| InstallError::IOAction {
            action: "create application metadata directory",
            source,
        })?;
        let staged = self.directory.join(format!("metadata-{}", self.changes.len()));
        fs::write(&staged, contents).map_err(|source| InstallError::IO {
            action: "write",
            path: staged.clone(),
            source,
        })?;
        self.replace(destination, Some(staged));
        Ok(())
    }

    fn commit(mut self) -> Result<(), InstallError> {
        for index in 0..self.changes.len() {
            if let Err(error) = self.apply(index) {
                let rollback = self.rollback();
                if rollback.is_empty() {
                    return Err(error);
                }
                self.preserve = true;
                return Err(InstallError::RollbackFailed {
                    label: "rollback failed",
                    primary: Box::new(error),
                    rollback_errors: rollback,
                    preserved_dir: Some(self.directory.clone()),
                });
            }
        }
        if let Err(error) = fs::remove_dir_all(&self.directory) {
            self.preserve = true;
            eprintln!(
                "application operation completed; could not remove backup {}: {error}",
                self.directory.display()
            );
        }
        Ok(())
    }

    fn apply(&mut self, index: usize) -> Result<(), InstallError> {
        let backup = self.directory.join(format!("backup-{index}"));
        let change = &mut self.changes[index];
        let destination = &change.destination;
        match &change.action {
            Action::Replace(staged) => {
                if path_entry_exists(destination)? {
                    fs::rename(destination, &backup).map_err(|source| InstallError::IO {
                        action: "back up",
                        path: destination.clone(),
                        source,
                    })?;
                    change.backup = Some(backup);
                }
                if let Some(staged) = staged {
                    fs::rename(staged, destination).map_err(|source| InstallError::IO {
                        action: "install",
                        path: destination.clone(),
                        source,
                    })?;
                    change.applied = true;
                }
            }
            Action::Link(target) => {
                create_symlink(target, destination)?;
                change.applied = true;
            }
            Action::Unlink(target) => {
                if read_link_state(destination)? != LinkState::Symlink(target.clone()) {
                    return Err(InstallError::CommandLinkChanged {
                        path: destination.clone(),
                    });
                }
                fs::remove_file(destination).map_err(|source| InstallError::IO {
                    action: "remove",
                    path: destination.clone(),
                    source,
                })?;
                change.applied = true;
            }
        }
        Ok(())
    }

    fn rollback(&mut self) -> Vec<InstallError> {
        let mut errors = Vec::new();
        for change in self.changes.iter().rev() {
            let undo = match &change.action {
                _ if !change.applied => Ok(()),
                Action::Unlink(target) => create_symlink(target, &change.destination),
                Action::Replace(_) | Action::Link(_) => remove_entry(&change.destination),
            };
            if let Err(error) = undo {
                errors.push(error);
                continue;
            }
            if let Some(backup) = &change.backup
                && let Err(source) = fs::rename(backup, &change.destination)
            {
                errors.push(InstallError::IO {
                    action: "restore",
                    path: change.destination.clone(),
                    source,
                });
            }
        }
        errors
    }
}

fn remove_entry(path: &Path) -> Result<(), InstallError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| InstallError::IO {
        action: "inspect",
        path: path.to_path_buf(),
        source,
    })?;
    let result = if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|source| InstallError::IO {
        action: "remove",
        path: path.to_path_buf(),
        source,
    })
}

impl Drop for Transaction {
    fn drop(&mut self) {
        if !self.preserve {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/app_install/transaction/mod.rs"]
mod tests;
