use std::{fs, path::Path};

pub(crate) fn copy_path_following_file_links(
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    let canonical_source = fs::canonicalize(source)
        .map_err(|err| format!("canonicalize staged bundle {}: {err}", source.display()))?;
    let destination_parent = destination.parent().ok_or_else(|| {
        format!(
            "staged install destination has no parent: {}",
            destination.display()
        )
    })?;
    let canonical_parent = fs::canonicalize(destination_parent).map_err(|err| {
        format!(
            "canonicalize install destination parent {}: {err}",
            destination_parent.display()
        )
    })?;
    let destination_name = destination.file_name().ok_or_else(|| {
        format!(
            "staged install destination has no file name: {}",
            destination.display()
        )
    })?;
    let canonical_destination = canonical_parent.join(destination_name);
    if canonical_destination.starts_with(&canonical_source) {
        return Err(format!(
            "install destination {} is nested inside staged bundle {}",
            canonical_destination.display(),
            canonical_source.display()
        ));
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            return Err(format!(
                "staged install destination already exists: {}",
                destination.display()
            ));
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "inspect staged install destination {}: {err}",
                destination.display()
            ));
        }
    }
    if let Err(error) = copy_entry(source, destination) {
        return match remove_partial_copy(destination) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(format!("{error}; cleanup failed: {cleanup_error}")),
        };
    }
    Ok(())
}

fn remove_partial_copy(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path)
                .map_err(|err| format!("remove partial install {}: {err}", path.display()))
        }
        Ok(_) => fs::remove_file(path)
            .map_err(|err| format!("remove partial install {}: {err}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("inspect partial install {}: {err}", path.display())),
    }
}

fn copy_entry(source: &Path, destination: &Path) -> Result<(), String> {
    let link_metadata = fs::symlink_metadata(source)
        .map_err(|err| format!("read metadata for {}: {err}", source.display()))?;
    let metadata = fs::metadata(source)
        .map_err(|err| format!("read metadata for {}: {err}", source.display()))?;
    if link_metadata.file_type().is_symlink() && metadata.is_dir() {
        return Err(format!(
            "staged bundle contains a directory symlink, which is not installable: {}",
            source.display()
        ));
    }
    if metadata.is_dir() {
        fs::create_dir(destination)
            .map_err(|err| format!("create {}: {err}", destination.display()))?;
        for entry in
            fs::read_dir(source).map_err(|err| format!("read {}: {err}", source.display()))?
        {
            let entry = entry.map_err(|err| format!("read {}: {err}", source.display()))?;
            copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
        }
        fs::set_permissions(destination, metadata.permissions())
            .map_err(|err| format!("set permissions on {}: {err}", destination.display()))?;
    } else if metadata.is_file() {
        fs::copy(source, destination).map_err(|err| {
            format!(
                "copy {} to {}: {err}",
                source.display(),
                destination.display()
            )
        })?;
    } else {
        return Err(format!(
            "unsupported staged bundle entry: {}",
            source.display()
        ));
    }
    Ok(())
}
