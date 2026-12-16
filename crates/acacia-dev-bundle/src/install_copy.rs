use std::{fs, path::Path};

use crate::install_error::InstallError;

pub(crate) fn copy_path_following_file_links(source: &Path, destination: &Path) -> Result<(), InstallError> {
    let canonical_source = fs::canonicalize(source).map_err(|err| InstallError::IO {
        action: "canonicalize staged bundle",
        path: source.to_path_buf(),
        source: err,
    })?;
    let destination_parent = destination.parent().ok_or_else(|| InstallError::PathMissingComponent {
        label: "staged install destination",
        missing: "parent",
        path: destination.to_path_buf(),
    })?;
    let canonical_parent = fs::canonicalize(destination_parent).map_err(|err| InstallError::IO {
        action: "canonicalize install destination parent",
        path: destination_parent.to_path_buf(),
        source: err,
    })?;
    let destination_name = destination
        .file_name()
        .ok_or_else(|| InstallError::PathMissingComponent {
            label: "staged install destination",
            missing: "file name",
            path: destination.to_path_buf(),
        })?;
    let canonical_destination = canonical_parent.join(destination_name);
    if canonical_destination.starts_with(&canonical_source) {
        return Err(InstallError::DestinationInsideSource {
            destination: canonical_destination,
            source_path: canonical_source,
        });
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            return Err(InstallError::InvalidPathKind {
                reason: "staged install destination already exists",
                path: destination.to_path_buf(),
            });
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(InstallError::IO {
                action: "inspect staged install destination",
                path: destination.to_path_buf(),
                source: err,
            });
        }
    }
    if let Err(error) = copy_entry(source, destination) {
        return match remove_partial_copy(destination) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(InstallError::RollbackFailed {
                label: "cleanup failed",
                primary: Box::new(error),
                rollback_errors: vec![cleanup_error],
                preserved_dir: None,
            }),
        };
    }
    Ok(())
}

fn remove_partial_copy(path: &Path) -> Result<(), InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path).map_err(|source| InstallError::IO {
                action: "remove partial install",
                path: path.to_path_buf(),
                source,
            })
        }
        Ok(_) => fs::remove_file(path).map_err(|source| InstallError::IO {
            action: "remove partial install",
            path: path.to_path_buf(),
            source,
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(InstallError::IO {
            action: "inspect partial install",
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn copy_entry(source: &Path, destination: &Path) -> Result<(), InstallError> {
    let link_metadata = fs::symlink_metadata(source).map_err(|err| InstallError::IO {
        action: "read metadata for",
        path: source.to_path_buf(),
        source: err,
    })?;
    let metadata = fs::metadata(source).map_err(|err| InstallError::IO {
        action: "read metadata for",
        path: source.to_path_buf(),
        source: err,
    })?;
    if link_metadata.file_type().is_symlink() && metadata.is_dir() {
        return Err(InstallError::InvalidPathKind {
            reason: "staged bundle contains a directory symlink, which is not installable",
            path: source.to_path_buf(),
        });
    }
    if metadata.is_dir() {
        fs::create_dir(destination).map_err(|err| InstallError::IO {
            action: "create",
            path: destination.to_path_buf(),
            source: err,
        })?;
        for entry in fs::read_dir(source).map_err(|err| InstallError::IO {
            action: "read",
            path: source.to_path_buf(),
            source: err,
        })? {
            let entry = entry.map_err(|err| InstallError::IO {
                action: "read",
                path: source.to_path_buf(),
                source: err,
            })?;
            copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
        }
        fs::set_permissions(destination, metadata.permissions()).map_err(|err| InstallError::IO {
            action: "set permissions on",
            path: destination.to_path_buf(),
            source: err,
        })?;
    } else if metadata.is_file() {
        fs::copy(source, destination).map_err(|err| InstallError::IOTransfer {
            action: "copy",
            prep: "to",
            first: source.to_path_buf(),
            second: destination.to_path_buf(),
            source: err,
        })?;
    } else {
        return Err(InstallError::InvalidPathKind {
            reason: "unsupported staged bundle entry",
            path: source.to_path_buf(),
        });
    }
    Ok(())
}
