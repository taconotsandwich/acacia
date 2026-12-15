use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use crate::InstallError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LinkState {
    Missing,
    Symlink(PathBuf),
    Other,
}

#[derive(Clone, Debug)]
pub(super) struct LinkSnapshot {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) state: LinkState,
}

pub(crate) fn read_link_state(path: &Path) -> Result<LinkState, InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            fs::read_link(path)
                .map(LinkState::Symlink)
                .map_err(|source| InstallError::Io {
                    action: "read link",
                    path: path.to_path_buf(),
                    source,
                })
        }
        Ok(_) => Ok(LinkState::Other),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(LinkState::Missing),
        Err(source) => Err(InstallError::Io {
            action: "inspect",
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub(super) fn replace_command_link(
    path: &Path,
    target: &Path,
    token: &str,
    expected: &LinkState,
) -> Result<(), InstallError> {
    match expected {
        LinkState::Missing => create_symlink(target, path),
        LinkState::Symlink(expected_target) => {
            let quarantine = take_expected_symlink(path, expected_target, token, "replace")?;
            if let Err(error) = create_symlink(target, path) {
                return match restore_quarantined_entry(path, &quarantine) {
                    Ok(()) => Err(error),
                    Err(restore_error) => Err(InstallError::RollbackFailed {
                        label: "link restore failed",
                        primary: Box::new(error),
                        rollback_errors: vec![restore_error],
                        preserved_dir: None,
                    }),
                };
            }
            cleanup_quarantined_link(&quarantine);
            Ok(())
        }
        LinkState::Other => Err(InstallError::NonSymlinkCommandPath {
            verb: "replace",
            path: path.to_path_buf(),
        }),
    }
}

pub(super) fn remove_link_if_target(path: &Path, expected: &Path, token: &str) -> Result<(), InstallError> {
    if let LinkState::Symlink(target) = read_link_state(path)?
        && target == expected
    {
        let quarantine = take_expected_symlink(path, expected, token, "remove")?;
        cleanup_quarantined_link(&quarantine);
    }
    Ok(())
}

pub(super) fn restore_links(
    snapshots: &[LinkSnapshot],
    transaction_states: &[LinkState],
    token: &str,
) -> Result<(), InstallError> {
    if snapshots.len() != transaction_states.len() {
        return Err(InstallError::IncompleteLinkRollbackState);
    }
    let mut errors = Vec::new();
    for (snapshot, transaction_state) in snapshots.iter().zip(transaction_states) {
        let result = (|| {
            let current = read_link_state(&snapshot.path)?;
            if current == snapshot.state {
                return Ok(());
            }
            if &current != transaction_state {
                return Err(InstallError::ConcurrentlyChangedCommand {
                    label: "refusing to replace a concurrently changed command link",
                    path: snapshot.path.clone(),
                });
            }
            match (&snapshot.state, current) {
                (LinkState::Missing, LinkState::Symlink(target)) => {
                    remove_link_if_target(&snapshot.path, &target, token)
                }
                (LinkState::Symlink(target), LinkState::Symlink(_)) => {
                    replace_command_link(&snapshot.path, target, token, transaction_state)
                }
                (LinkState::Symlink(target), LinkState::Missing) => create_symlink(target, &snapshot.path),
                (_, LinkState::Other) | (LinkState::Other, _) => Err(InstallError::CannotRestoreNonSymlinkCommand {
                    path: snapshot.path.clone(),
                }),
                (LinkState::Missing, LinkState::Missing) => Ok(()),
            }
        })();
        if let Err(error) = result {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(InstallError::MultipleLinkRestoreFailures { errors })
    }
}

fn take_expected_symlink(path: &Path, expected: &Path, token: &str, kind: &str) -> Result<PathBuf, InstallError> {
    let quarantine = transaction_link_path(path, token, kind)?;
    fs::rename(path, &quarantine).map_err(|source| InstallError::IoTransfer {
        action: "move command link",
        prep: "to",
        first: path.to_path_buf(),
        second: quarantine.clone(),
        source,
    })?;
    match read_link_state(&quarantine) {
        Ok(LinkState::Symlink(actual)) if actual == expected => Ok(quarantine),
        Ok(_) => {
            let restore = restore_quarantined_entry(path, &quarantine);
            match restore {
                Ok(()) => Err(InstallError::ConcurrentlyChangedCommand {
                    label: "refusing to alter a concurrently changed command path",
                    path: path.to_path_buf(),
                }),
                Err(source) => Err(InstallError::QuarantineRestoreFailed {
                    quarantine,
                    source: Box::new(source),
                }),
            }
        }
        Err(source) => Err(InstallError::InspectQuarantinedEntry {
            quarantine,
            source: Box::new(source),
        }),
    }
}

fn transaction_link_path(path: &Path, token: &str, kind: &str) -> Result<PathBuf, InstallError> {
    let parent = path.parent().ok_or_else(|| InstallError::PathMissingComponent {
        label: "command path",
        missing: "parent",
        path: path.to_path_buf(),
    })?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| InstallError::PathMissingComponent {
            label: "command path",
            missing: "valid name",
            path: path.to_path_buf(),
        })?;
    let transaction = parent.join(format!(".{name}.{kind}-{token}"));
    match fs::symlink_metadata(&transaction) {
        Ok(_) => Err(InstallError::StaleTransactionPath {
            label: "command link transaction",
            path: transaction,
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(transaction),
        Err(source) => Err(InstallError::Io {
            action: "inspect",
            path: transaction,
            source,
        }),
    }
}

fn restore_quarantined_entry(path: &Path, quarantine: &Path) -> Result<(), InstallError> {
    let metadata = fs::symlink_metadata(quarantine).map_err(|source| InstallError::Io {
        action: "inspect preserved entry",
        path: quarantine.to_path_buf(),
        source,
    })?;
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(quarantine).map_err(|source| InstallError::Io {
            action: "read preserved link",
            path: quarantine.to_path_buf(),
            source,
        })?;
        create_symlink(&target, path)?;
    } else if metadata.is_file() {
        fs::hard_link(quarantine, path).map_err(|source| InstallError::IoTransfer {
            action: "restore preserved file",
            prep: "at",
            first: quarantine.to_path_buf(),
            second: path.to_path_buf(),
            source,
        })?;
    } else {
        return Err(InstallError::InvalidPathKind {
            reason: "preserved non-file command entry remains at",
            path: quarantine.to_path_buf(),
        });
    }
    fs::remove_file(quarantine).map_err(|source| InstallError::Io {
        action: "remove preserved entry",
        path: quarantine.to_path_buf(),
        source,
    })
}

fn cleanup_quarantined_link(path: &Path) {
    if let Err(err) = fs::remove_file(path) {
        eprintln!(
            "warning: command link update succeeded but cleanup failed for {}: {err}",
            path.display()
        );
    }
}

#[cfg(unix)]
pub(crate) fn create_symlink(target: &Path, link: &Path) -> Result<(), InstallError> {
    std::os::unix::fs::symlink(target, link).map_err(|source| InstallError::IoTransfer {
        action: "link",
        prep: "to",
        first: link.to_path_buf(),
        second: target.to_path_buf(),
        source,
    })
}

#[cfg(not(unix))]
pub(crate) fn create_symlink(_target: &Path, _link: &Path) -> Result<(), InstallError> {
    Err(InstallError::UnixPlatformRequired {
        message: "development bundle installation requires Linux or macOS",
    })
}

#[cfg(all(test, unix))]
#[path = "../tests/dev_install/links/mod.rs"]
mod tests;
