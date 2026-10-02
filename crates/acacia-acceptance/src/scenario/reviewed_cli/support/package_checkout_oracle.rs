use std::{fs, path::Path};

use super::{inventory::read_bounded_artifact_file, local_registry::read_registry_file_at_commit};

#[derive(Debug)]
pub(in crate::scenario) struct ExactCheckoutFiles {
    pub(in crate::scenario) release_marker: String,
    pub(in crate::scenario) commit_marker: String,
}

pub(in crate::scenario) fn inspect_exact_checkout_files(
    checkout: &Path,
    source_repository: &Path,
    expected_commit: &str,
) -> Result<ExactCheckoutFiles, String> {
    let manifest = read_regular_file(&checkout.join("package.toml"), "checkout manifest")?;
    let release_marker = read_regular_file(
        &checkout.join("package-release.txt"),
        "checkout release marker",
    )?;
    let commit_marker =
        read_regular_file(&checkout.join(".acacia-commit"), "checkout commit marker")?;

    let expected_manifest =
        read_registry_file_at_commit(source_repository, expected_commit, "package.toml")?;
    let expected_release_marker =
        read_registry_file_at_commit(source_repository, expected_commit, "package-release.txt")?;
    require_exact_bytes("package.toml", &manifest, &expected_manifest)?;
    require_exact_bytes(
        "package-release.txt",
        &release_marker,
        &expected_release_marker,
    )?;
    require_exact_bytes(".acacia-commit", &commit_marker, expected_commit.as_bytes())?;

    Ok(ExactCheckoutFiles {
        release_marker: String::from_utf8(release_marker)
            .map_err(|_| "checkout package-release.txt is not UTF-8".to_owned())?,
        commit_marker: String::from_utf8(commit_marker)
            .map_err(|_| "checkout .acacia-commit is not UTF-8".to_owned())?,
    })
}

/// Require one acacia-pkg advisory lock: an empty regular file that stays in
/// place after the lock is released.
pub(in crate::scenario) fn require_package_lock_file(
    path: &Path,
    label: &str,
) -> Result<(), String> {
    if read_regular_file(path, label)?.is_empty() {
        Ok(())
    } else {
        Err(format!("{label} {} is not empty", path.display()))
    }
}

fn read_regular_file(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("inspect {label}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "{label} {} is not one regular file",
            path.display()
        ));
    }
    read_bounded_artifact_file(path, Some(metadata.len()))
        .map_err(|error| format!("read {label}: {error}"))
}

fn require_exact_bytes(label: &str, observed: &[u8], expected: &[u8]) -> Result<(), String> {
    if observed == expected {
        Ok(())
    } else {
        Err(format!(
            "checked-out `{label}` differs from the reviewed source-commit bytes"
        ))
    }
}

#[cfg(test)]
#[path = "../../../tests/scenario/reviewed_cli/support/package_checkout_oracle/mod.rs"]
mod tests;
