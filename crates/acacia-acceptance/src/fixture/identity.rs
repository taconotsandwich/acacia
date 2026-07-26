use std::{collections::BTreeMap, fs, path::Path};

use acacia_validation::EvidenceDigest;

use super::{require_directory, FixtureFileIdentity, FixtureIdentity, FixtureIsolationError};

pub(super) fn collect_fixture_identity(
    root: &Path,
    directory: &Path,
    files: &mut Vec<FixtureFileIdentity>,
) -> Result<(), FixtureIsolationError> {
    require_directory(directory, "fixture identity directory")?;
    let mut entries = fs::read_dir(directory)
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "read fixture identity directory {}: {error}",
                directory.display()
            ))
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            FixtureIsolationError::new(format!(
                "enumerate fixture identity directory {}: {error}",
                directory.display()
            ))
        })?;
    entries.sort_by_key(fs::DirEntry::file_name);

    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            FixtureIsolationError::new(format!(
                "inspect fixture identity entry {}: {error}",
                path.display()
            ))
        })?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(FixtureIsolationError::new(format!(
                "fixture identity entry {} is a symbolic link",
                path.display()
            )));
        }
        if file_type.is_dir() {
            collect_fixture_identity(root, &path, files)?;
            continue;
        }
        if !file_type.is_file() {
            return Err(FixtureIsolationError::new(format!(
                "fixture identity entry {} is not a regular file or directory",
                path.display()
            )));
        }

        let relative = path.strip_prefix(root).map_err(|_| {
            FixtureIsolationError::new(format!(
                "fixture identity entry {} escaped source root {}",
                path.display(),
                root.display()
            ))
        })?;
        let relative_path = canonical_relative_path(relative)?;
        let bytes = fs::read(&path).map_err(|error| {
            FixtureIsolationError::new(format!(
                "read fixture identity file {}: {error}",
                path.display()
            ))
        })?;
        let after = fs::symlink_metadata(&path).map_err(|error| {
            FixtureIsolationError::new(format!(
                "reinspect fixture identity file {}: {error}",
                path.display()
            ))
        })?;
        let observed_mode = permission_mode(&metadata);
        if !after.file_type().is_file()
            || after.len() != bytes.len() as u64
            || permission_mode(&after) != observed_mode
        {
            return Err(FixtureIsolationError::new(format!(
                "fixture identity file {} changed while being read",
                path.display()
            )));
        }
        files.push(FixtureFileIdentity {
            relative_path,
            permission_mode: observed_mode,
            byte_length: bytes.len() as u64,
            content_digest: EvidenceDigest::from_bytes(&bytes),
            contents: bytes,
        });
    }
    Ok(())
}

pub(crate) fn fixture_content_digest(files: &[FixtureFileIdentity]) -> EvidenceDigest {
    let mut encoded = Vec::new();
    for file in files {
        append_identity_field(&mut encoded, file.relative_path.as_bytes());
        append_identity_field(&mut encoded, &file.permission_mode.to_be_bytes());
        append_identity_field(&mut encoded, &file.contents);
    }
    append_identity_field(&mut encoded, &(files.len() as u64).to_be_bytes());
    EvidenceDigest::from_bytes(&encoded)
}

pub fn fixture_inventory_digest(
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<EvidenceDigest, FixtureIsolationError> {
    if fixtures.is_empty() {
        return Err(FixtureIsolationError::new(
            "fixture inventory must not be empty".to_owned(),
        ));
    }
    let mut encoded = Vec::new();
    for (scenario_id, fixture) in fixtures {
        let source_path = fixture.source_path.to_str().ok_or_else(|| {
            FixtureIsolationError::new(format!(
                "fixture source {} is not valid UTF-8",
                fixture.source_path.display()
            ))
        })?;
        append_identity_field(&mut encoded, scenario_id.as_bytes());
        append_identity_field(&mut encoded, fixture.source_kind.as_str().as_bytes());
        append_identity_field(&mut encoded, fixture.name.as_bytes());
        append_identity_field(&mut encoded, source_path.as_bytes());
        append_identity_field(&mut encoded, fixture.content_digest.as_str().as_bytes());
        for file in &fixture.files {
            append_identity_field(&mut encoded, file.relative_path.as_bytes());
            append_identity_field(&mut encoded, &file.permission_mode.to_be_bytes());
            append_identity_field(&mut encoded, &file.contents);
        }
    }
    append_identity_field(&mut encoded, &(fixtures.len() as u64).to_be_bytes());
    Ok(EvidenceDigest::from_bytes(&encoded))
}

#[cfg(unix)]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    u32::from(metadata.permissions().readonly())
}

fn canonical_relative_path(path: &Path) -> Result<String, FixtureIsolationError> {
    let parts = path
        .components()
        .map(|component| {
            component
                .as_os_str()
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| {
                    FixtureIsolationError::new(format!(
                        "fixture identity path {} is not valid UTF-8",
                        path.display()
                    ))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if parts.is_empty() {
        return Err(FixtureIsolationError::new(
            "fixture identity path cannot be empty".to_owned(),
        ));
    }
    Ok(parts.join("/"))
}

fn append_identity_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}
