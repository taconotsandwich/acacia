use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    dev_install::{path_entry_exists, sibling_transaction_path, transaction_token},
    install_copy::copy_path_following_file_links,
};

use super::layout::{Layout, Receipt};

pub(super) fn install(
    source: &Path,
    layout: &Layout,
    sign: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    layout.installed()?;
    let launcher = if layout.platform.is_macos() {
        "Contents/MacOS/acacia"
    } else {
        "bin/acacia-launcher-app"
    };
    if !source.join(launcher).is_file() {
        return Err(format!(
            "application bundle is missing {}",
            source.join(launcher).display()
        ));
    }
    let mut transaction = Transaction::new(layout)?;
    let staged = transaction
        .directory
        .join(layout.payload.file_name().unwrap());
    copy_path_following_file_links(source, &staged)?;
    sign(&staged)?;
    let desktop = layout.desktop_contents();
    let receipt = Receipt::for_directory(&staged, desktop.clone())?;
    transaction.replace(&layout.payload, Some(staged));
    if let (Some(path), Some(contents)) = (&layout.desktop, desktop) {
        transaction.write(path, &contents)?;
    }
    transaction.write(&layout.receipt, &receipt.text())?;
    layout.installed()?;
    transaction.commit()
}

pub(super) fn uninstall(layout: &Layout) -> Result<bool, String> {
    if layout.installed()?.is_none() {
        return Ok(false);
    }
    let mut transaction = Transaction::new(layout)?;
    transaction.replace(&layout.payload, None);
    if let Some(path) = &layout.desktop {
        if path_entry_exists(path)? {
            transaction.replace(path, None);
        }
    }
    transaction.replace(&layout.receipt, None);
    transaction.commit()?;
    Ok(true)
}

struct Change {
    destination: PathBuf,
    staged: Option<PathBuf>,
    backup: Option<PathBuf>,
    installed: bool,
}

pub(super) struct Transaction {
    directory: PathBuf,
    changes: Vec<Change>,
    preserve: bool,
}

impl Transaction {
    fn new(layout: &Layout) -> Result<Self, String> {
        layout.validate()?;
        let directory =
            sibling_transaction_path(&layout.payload, "transaction", &transaction_token())?;
        fs::create_dir(&directory)
            .map_err(|err| format!("create {}: {err}", directory.display()))?;
        Ok(Self {
            directory,
            changes: Vec::new(),
            preserve: false,
        })
    }

    fn replace(&mut self, destination: &Path, staged: Option<PathBuf>) {
        self.changes.push(Change {
            destination: destination.to_path_buf(),
            staged,
            backup: None,
            installed: false,
        });
    }

    fn write(&mut self, destination: &Path, contents: &str) -> Result<(), String> {
        fs::create_dir_all(destination.parent().unwrap())
            .map_err(|err| format!("create application metadata directory: {err}"))?;
        let staged = self
            .directory
            .join(format!("metadata-{}", self.changes.len()));
        fs::write(&staged, contents).map_err(|err| format!("write {}: {err}", staged.display()))?;
        self.replace(destination, Some(staged));
        Ok(())
    }

    fn commit(mut self) -> Result<(), String> {
        for index in 0..self.changes.len() {
            if let Err(error) = self.apply(index) {
                let rollback = self.rollback();
                if rollback.is_empty() {
                    return Err(error);
                }
                self.preserve = true;
                return Err(format!(
                    "{error}; rollback failed: {}; recovery files preserved at {}",
                    rollback.join("; "),
                    self.directory.display()
                ));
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

    fn apply(&mut self, index: usize) -> Result<(), String> {
        let change = &mut self.changes[index];
        if path_entry_exists(&change.destination)? {
            let backup = self.directory.join(format!("backup-{index}"));
            fs::rename(&change.destination, &backup)
                .map_err(|err| format!("back up {}: {err}", change.destination.display()))?;
            change.backup = Some(backup);
        }
        if let Some(staged) = &change.staged {
            fs::rename(staged, &change.destination)
                .map_err(|err| format!("install {}: {err}", change.destination.display()))?;
            change.installed = true;
        }
        Ok(())
    }

    fn rollback(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        for change in self.changes.iter().rev() {
            if change.installed {
                if let Err(error) = remove_entry(&change.destination) {
                    errors.push(error);
                    continue;
                }
            }
            if let Some(backup) = &change.backup {
                if let Err(error) = fs::rename(backup, &change.destination) {
                    errors.push(format!("restore {}: {error}", change.destination.display()));
                }
            }
        }
        errors
    }
}

fn remove_entry(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|err| format!("inspect {}: {err}", path.display()))?;
    let result = if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|err| format!("remove {}: {err}", path.display()))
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
