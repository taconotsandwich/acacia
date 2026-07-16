use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum LinkState {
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

pub(super) fn read_link_state(path: &Path) -> Result<LinkState, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => fs::read_link(path)
            .map(LinkState::Symlink)
            .map_err(|err| format!("read link {}: {err}", path.display())),
        Ok(_) => Ok(LinkState::Other),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(LinkState::Missing),
        Err(err) => Err(format!("inspect {}: {err}", path.display())),
    }
}

pub(super) fn replace_command_link(
    path: &Path,
    target: &Path,
    token: &str,
    expected: &LinkState,
) -> Result<(), String> {
    match expected {
        LinkState::Missing => create_symlink(target, path),
        LinkState::Symlink(expected_target) => {
            let quarantine = take_expected_symlink(path, expected_target, token, "replace")?;
            if let Err(error) = create_symlink(target, path) {
                return match restore_quarantined_entry(path, &quarantine) {
                    Ok(()) => Err(error),
                    Err(restore_error) => {
                        Err(format!("{error}; link restore failed: {restore_error}"))
                    }
                };
            }
            cleanup_quarantined_link(&quarantine);
            Ok(())
        }
        LinkState::Other => Err(format!(
            "refusing to replace non-symlink command path {}",
            path.display()
        )),
    }
}

pub(super) fn remove_link_if_target(
    path: &Path,
    expected: &Path,
    token: &str,
) -> Result<(), String> {
    if let LinkState::Symlink(target) = read_link_state(path)? {
        if target == expected {
            let quarantine = take_expected_symlink(path, expected, token, "remove")?;
            cleanup_quarantined_link(&quarantine);
        }
    }
    Ok(())
}

pub(super) fn restore_links(
    snapshots: &[LinkSnapshot],
    transaction_states: &[LinkState],
    token: &str,
) -> Result<(), String> {
    if snapshots.len() != transaction_states.len() {
        return Err("command link rollback state is incomplete".to_string());
    }
    let mut errors = Vec::new();
    for (snapshot, transaction_state) in snapshots.iter().zip(transaction_states) {
        let result = (|| {
            let current = read_link_state(&snapshot.path)?;
            if current == snapshot.state {
                return Ok(());
            }
            if &current != transaction_state {
                return Err(format!(
                    "refusing to replace a concurrently changed command link {}",
                    snapshot.path.display()
                ));
            }
            match (&snapshot.state, current) {
                (LinkState::Missing, LinkState::Symlink(target)) => {
                    remove_link_if_target(&snapshot.path, &target, token)
                }
                (LinkState::Symlink(target), LinkState::Symlink(_)) => {
                    replace_command_link(&snapshot.path, target, token, transaction_state)
                }
                (LinkState::Symlink(target), LinkState::Missing) => {
                    create_symlink(target, &snapshot.path)
                }
                (_, LinkState::Other) | (LinkState::Other, _) => Err(format!(
                    "refusing to alter command path while restoring {}",
                    snapshot.path.display()
                )),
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
        Err(errors.join("; "))
    }
}

fn take_expected_symlink(
    path: &Path,
    expected: &Path,
    token: &str,
    kind: &str,
) -> Result<PathBuf, String> {
    let quarantine = transaction_link_path(path, token, kind)?;
    fs::rename(path, &quarantine).map_err(|err| {
        format!(
            "move command link {} to {}: {err}",
            path.display(),
            quarantine.display()
        )
    })?;
    match read_link_state(&quarantine) {
        Ok(LinkState::Symlink(actual)) if actual == expected => Ok(quarantine),
        Ok(_) => {
            let restore = restore_quarantined_entry(path, &quarantine);
            match restore {
                Ok(()) => Err(format!(
                    "refusing to alter a concurrently changed command path {}",
                    path.display()
                )),
                Err(error) => Err(format!(
                    "concurrently changed command entry preserved at {}; restore failed: {error}",
                    quarantine.display()
                )),
            }
        }
        Err(error) => Err(format!(
            "inspect quarantined command entry {}: {error}",
            quarantine.display()
        )),
    }
}

fn transaction_link_path(path: &Path, token: &str, kind: &str) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("command path has no parent: {}", path.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("command path has no valid name: {}", path.display()))?;
    let transaction = parent.join(format!(".{name}.{kind}-{token}"));
    match fs::symlink_metadata(&transaction) {
        Ok(_) => Err(format!(
            "stale command link transaction exists: {}",
            transaction.display()
        )),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(transaction),
        Err(err) => Err(format!("inspect {}: {err}", transaction.display())),
    }
}

fn restore_quarantined_entry(path: &Path, quarantine: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(quarantine)
        .map_err(|err| format!("inspect preserved entry {}: {err}", quarantine.display()))?;
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(quarantine)
            .map_err(|err| format!("read preserved link {}: {err}", quarantine.display()))?;
        create_symlink(&target, path)?;
    } else if metadata.is_file() {
        fs::hard_link(quarantine, path).map_err(|err| {
            format!(
                "restore preserved file {} at {}: {err}",
                quarantine.display(),
                path.display()
            )
        })?;
    } else {
        return Err(format!(
            "preserved non-file command entry remains at {}",
            quarantine.display()
        ));
    }
    fs::remove_file(quarantine)
        .map_err(|err| format!("remove preserved entry {}: {err}", quarantine.display()))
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
fn create_symlink(target: &Path, link: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(target, link)
        .map_err(|err| format!("link {} to {}: {err}", link.display(), target.display()))
}

#[cfg(not(unix))]
fn create_symlink(_target: &Path, _link: &Path) -> Result<(), String> {
    Err("development bundle installation requires Linux or macOS".to_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn quarantine_restores_an_entry_replaced_after_validation() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("acacia");
        let expected = temp.path().join("transaction");
        let foreign = temp.path().join("foreign");
        std::os::unix::fs::symlink(&foreign, &path).unwrap();

        let error = take_expected_symlink(&path, &expected, "1-1", "remove").unwrap_err();

        assert!(error.contains("concurrently changed command path"));
        assert_eq!(fs::read_link(&path).unwrap(), foreign);
        assert!(fs::symlink_metadata(temp.path().join(".acacia.remove-1-1")).is_err());

        fs::remove_file(&path).unwrap();
        fs::write(&path, b"foreign-file").unwrap();
        let error = take_expected_symlink(&path, &expected, "1-2", "remove").unwrap_err();
        assert!(error.contains("concurrently changed command path"));
        assert_eq!(fs::read(&path).unwrap(), b"foreign-file");
    }
}
