use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn publish_executable(
    label: &str,
    source: &Path,
    destination: &Path,
) -> Result<(), String> {
    let metadata = fs::metadata(source)
        .map_err(|error| format!("inspect {label} {}: {error}", source.display()))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "{label} {} is not a nonempty regular file",
            source.display()
        ));
    }
    let parent = destination.parent().ok_or_else(|| {
        format!(
            "{label} destination {} has no parent",
            destination.display()
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("create {label} destination {}: {error}", parent.display()))?;
    let temporary = temporary_path(parent);
    remove_generated_file(&temporary)?;
    fs::copy(source, &temporary).map_err(|error| {
        format!(
            "copy {label} {} to {}: {error}",
            source.display(),
            temporary.display()
        )
    })?;
    fs::set_permissions(&temporary, metadata.permissions()).map_err(|error| {
        format!(
            "preserve {label} permissions at {}: {error}",
            temporary.display()
        )
    })?;
    fs::File::open(&temporary)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("synchronize {label} {}: {error}", temporary.display()))?;
    remove_generated_file(destination)?;
    fs::rename(&temporary, destination)
        .map_err(|error| format!("publish {label} {}: {error}", destination.display()))?;
    let published = fs::metadata(destination).map_err(|error| {
        format!(
            "inspect published {label} {}: {error}",
            destination.display()
        )
    })?;
    if published.is_file() && published.len() == metadata.len() {
        Ok(())
    } else {
        Err(format!(
            "published {label} {} does not retain its source size",
            destination.display()
        ))
    }
}

fn temporary_path(parent: &Path) -> PathBuf {
    parent.join(format!(".acacia-test-artifact-{}.tmp", std::process::id()))
}

fn remove_generated_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("remove generated file {}: {error}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_publication_preserves_exact_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        let destination = directory.path().join("nested/destination");
        fs::write(&source, b"fixture executable").unwrap();

        publish_executable("fixture", &source, &destination).unwrap();

        assert_eq!(fs::read(destination).unwrap(), b"fixture executable");
    }

    #[test]
    fn executable_publication_rejects_empty_sources() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        fs::write(&source, []).unwrap();

        assert!(
            publish_executable("fixture", &source, &directory.path().join("destination")).is_err()
        );
    }
}
