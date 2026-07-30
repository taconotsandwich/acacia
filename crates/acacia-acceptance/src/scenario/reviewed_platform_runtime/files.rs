use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

use acacia_validation::EvidenceDigest;

use super::artifact::{TargetRuntimeFileIdentity, TargetRuntimeInputArtifact};
use crate::bounded_file::read_bounded_nofollow_regular_file;

pub const TARGET_RUNTIME_PACKAGE_PATH_ENV: &str = "ACACIA_ACCEPTANCE_TARGET_RUNTIME_PACKAGE_PATH";
pub const TARGET_RUNTIME_EXECUTABLE_PATH_ENV: &str =
    "ACACIA_ACCEPTANCE_TARGET_RUNTIME_EXECUTABLE_PATH";

const MAX_TARGET_RUNTIME_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug)]
struct TargetRuntimeFileOwner {
    source_path: PathBuf,
    hosted_path: PathBuf,
    identity: TargetRuntimeFileIdentity,
}

#[derive(Clone, Debug)]
pub(super) struct TargetRuntimeArtifacts {
    package: TargetRuntimeFileOwner,
    executable: TargetRuntimeFileOwner,
}

impl TargetRuntimeArtifacts {
    pub(super) fn capture_from_environment(workspace_root: &Path) -> Result<Self, String> {
        let package = configured_path(TARGET_RUNTIME_PACKAGE_PATH_ENV)?;
        let executable = configured_path(TARGET_RUNTIME_EXECUTABLE_PATH_ENV)?;
        Self::capture_and_host(workspace_root, &package, &executable)
    }

    pub(super) fn capture_and_host(
        workspace_root: &Path,
        package: &Path,
        executable: &Path,
    ) -> Result<Self, String> {
        let producer_root = workspace_root.join("target-runtime-producers");
        fs::create_dir(&producer_root).map_err(|error| {
            format!(
                "create target-runtime producer root {}: {error}",
                producer_root.display()
            )
        })?;
        let package = TargetRuntimeFileOwner::capture_and_host(
            package,
            &producer_root.join("package"),
            "target-runtime package",
        )?;
        let executable = TargetRuntimeFileOwner::capture_and_host(
            executable,
            &producer_root.join("executable"),
            "target-runtime executable",
        )?;
        let artifacts = Self {
            package,
            executable,
        };
        artifacts.validate_unchanged()?;
        Ok(artifacts)
    }

    pub(super) fn package_input(&self) -> Result<TargetRuntimeInputArtifact, String> {
        self.package.input()
    }

    pub(super) fn executable_input(&self) -> Result<TargetRuntimeInputArtifact, String> {
        self.executable.input()
    }

    pub(super) fn package_identity(&self) -> &TargetRuntimeFileIdentity {
        &self.package.identity
    }

    pub(super) fn executable_identity(&self) -> &TargetRuntimeFileIdentity {
        &self.executable.identity
    }

    pub(super) fn validate_unchanged(&self) -> Result<(), String> {
        let mut failures = Vec::new();
        if let Err(error) = self.package.validate_unchanged("target-runtime package") {
            failures.push(error);
        }
        if let Err(error) = self
            .executable
            .validate_unchanged("target-runtime executable")
        {
            failures.push(error);
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

impl TargetRuntimeFileOwner {
    fn capture_and_host(source: &Path, role_root: &Path, label: &str) -> Result<Self, String> {
        let source_path = canonical_regular_path(source, label)?;
        let file_name = source_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| format!("{label} file name must be nonempty UTF-8"))?
            .to_owned();
        let bytes = read(&source_path, label, None)?;
        let identity = TargetRuntimeFileIdentity {
            file_name: file_name.clone(),
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(&bytes),
        };
        fs::create_dir(role_root).map_err(|error| {
            format!(
                "create hosted {label} directory {}: {error}",
                role_root.display()
            )
        })?;
        let hosted_path = role_root.join(file_name);
        let mut hosted = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&hosted_path)
            .map_err(|error| {
                format!(
                    "create hosted {label} {} without replacement: {error}",
                    hosted_path.display()
                )
            })?;
        hosted
            .write_all(&bytes)
            .map_err(|error| format!("write hosted {label}: {error}"))?;
        hosted
            .sync_all()
            .map_err(|error| format!("sync hosted {label}: {error}"))?;
        drop(hosted);
        let owner = Self {
            source_path,
            hosted_path,
            identity,
        };
        owner.validate_unchanged(label)?;
        Ok(owner)
    }

    fn input(&self) -> Result<TargetRuntimeInputArtifact, String> {
        let path = self.hosted_path.to_str().ok_or_else(|| {
            format!(
                "hosted target-runtime artifact path is not UTF-8: {}",
                self.hosted_path.display()
            )
        })?;
        Ok(TargetRuntimeInputArtifact {
            path: path.to_owned(),
            identity: self.identity.clone(),
        })
    }

    fn validate_unchanged(&self, label: &str) -> Result<(), String> {
        validate_file(
            &self.source_path,
            &self.identity,
            &format!("retained {label}"),
        )?;
        validate_file(
            &self.hosted_path,
            &self.identity,
            &format!("hosted {label}"),
        )
    }
}

fn configured_path(variable: &'static str) -> Result<PathBuf, String> {
    let value = std::env::var_os(variable)
        .ok_or_else(|| format!("{variable} must name one retained producer artifact"))?;
    if value.is_empty() {
        return Err(format!("{variable} must not be empty"));
    }
    Ok(PathBuf::from(value))
}

fn canonical_regular_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{label} path {} is not absolute", path.display()));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} {}: {error}", path.display()))?;
    if canonical != path {
        return Err(format!(
            "{label} path {} is not canonical {}",
            path.display(),
            canonical.display()
        ));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("inspect named {label} {}: {error}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{label} {} is not one real file", path.display()));
    }
    Ok(canonical)
}

fn validate_file(
    path: &Path,
    expected: &TargetRuntimeFileIdentity,
    label: &str,
) -> Result<(), String> {
    let bytes = read(path, label, Some(expected.byte_length))?;
    let observed = TargetRuntimeFileIdentity {
        file_name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned(),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(&bytes),
    };
    if observed == *expected {
        Ok(())
    } else {
        Err(format!(
            "{label} {} changed: expected {expected:#?}, observed {observed:#?}",
            path.display()
        ))
    }
}

fn read(path: &Path, label: &str, expected_length: Option<u64>) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, MAX_TARGET_RUNTIME_FILE_BYTES, expected_length)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producer_capture_hosts_exact_files_and_detects_source_mutation() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        fs::create_dir(&workspace).unwrap();
        let package = root.path().join("probe.apk");
        let executable = root.path().join("probe-runtime.so");
        fs::write(&package, b"package bytes").unwrap();
        fs::write(&executable, b"executable bytes").unwrap();
        let package = package.canonicalize().unwrap();
        let executable = executable.canonicalize().unwrap();

        let artifacts =
            TargetRuntimeArtifacts::capture_and_host(&workspace, &package, &executable).unwrap();
        artifacts.validate_unchanged().unwrap();
        assert_eq!(
            artifacts.package_input().unwrap().identity,
            *artifacts.package_identity()
        );
        assert_eq!(
            artifacts.executable_input().unwrap().identity,
            *artifacts.executable_identity()
        );

        fs::write(&package, b"changed bytes").unwrap();
        let error = artifacts.validate_unchanged().unwrap_err();
        assert!(error.contains("retained target-runtime package"));
        assert!(error.contains("changed"));

        fs::write(&package, b"package bytes").unwrap();
        let hosted = PathBuf::from(artifacts.executable_input().unwrap().path);
        fs::write(hosted, b"changed hosted executable").unwrap();
        let error = artifacts.validate_unchanged().unwrap_err();
        assert!(error.contains("hosted target-runtime executable"));
        assert!(error.contains("differs"));
    }
}
