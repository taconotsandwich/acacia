use std::{fs, path::Path};

use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use semver::Version;

use super::{
    package_oracle::{render_reviewed_lock, ReviewedLockEntry},
    ResolvedProjection,
};
use crate::scenario::process_observation::{path_entry_exists, read_bounded_regular_file};

const LOCKFILE_LIMIT: u64 = 1024 * 1024;

#[derive(Debug)]
pub(in crate::scenario) struct ObservedLockfile {
    pub(in crate::scenario) bytes: String,
    pub(in crate::scenario) semantic: Lockfile,
}

#[derive(Debug)]
pub(in crate::scenario) struct ReviewedLockfile {
    pub(in crate::scenario) bytes: String,
    pub(in crate::scenario) semantic: Lockfile,
}

pub(in crate::scenario) fn write_project_manifest(
    root: &Path,
    diamond: bool,
) -> Result<(), String> {
    let packages = if diamond {
        "c11-alpha = { registry = true, version = \"=1.0.0\" }\n\
         c11-beta = { registry = true, version = \"=1.0.0\" }\n"
    } else {
        "c11-cycle-a = { registry = true, version = \"=1.0.0\" }\n"
    };
    fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"c11-package-cli-probe\"\nversion = \"0.1.0\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = []\n\n\
             [packages]\n{packages}"
        ),
    )
    .map_err(|error| format!("write package CLI project manifest: {error}"))
}

pub(in crate::scenario) fn read_lockfile(root: &Path) -> Result<Option<ObservedLockfile>, String> {
    let path = root.join("packages.lock");
    if !path_entry_exists(&path)? {
        return Ok(None);
    }
    let bytes = read_bounded_regular_file(&path, LOCKFILE_LIMIT, "CLI packages.lock")?;
    let bytes =
        String::from_utf8(bytes).map_err(|_| "CLI packages.lock is not exact UTF-8".to_owned())?;
    let semantic =
        Lockfile::from_toml(&bytes).map_err(|error| format!("parse CLI packages.lock: {error}"))?;
    Ok(Some(ObservedLockfile { bytes, semantic }))
}

pub(in crate::scenario) fn reviewed_diamond_lockfile(
    root: &Path,
) -> Result<ReviewedLockfile, String> {
    let mut semantic = Lockfile::new();
    let mut reviewed_entries = Vec::new();
    for (name, version, commit, dependencies) in [
        (
            "c11-alpha",
            Version::new(1, 0, 0),
            "10a8f448d4f52569c4296f8fdef9363d6d8617af",
            vec!["c11-shared".to_owned()],
        ),
        (
            "c11-beta",
            Version::new(1, 0, 0),
            "1b02a47f8466f41337c168598a5a422f2d47ca1d",
            vec!["c11-shared".to_owned()],
        ),
        (
            "c11-shared",
            Version::new(2, 4, 0),
            "02a61af50db5829c9e2ef605e0ccf8f48bcef29d",
            Vec::new(),
        ),
    ] {
        let repository = root.join(".c11-local-registry").join(name);
        let repository = repository.to_str().ok_or_else(|| {
            format!(
                "reviewed local registry path is not UTF-8: {}",
                repository.display()
            )
        })?;
        let reviewed = ReviewedLockEntry {
            name: name.to_owned(),
            version: version.to_string(),
            source: format!("git+{repository}?tag=v{version}"),
            commit: commit.to_owned(),
            dependencies,
        };
        semantic.packages.push(LockfileEntry {
            name: reviewed.name.clone(),
            version: reviewed.version.clone(),
            source: reviewed.source.clone(),
            commit: reviewed.commit.clone(),
            dependencies: reviewed.dependencies.clone(),
        });
        reviewed_entries.push(reviewed);
    }
    Ok(ReviewedLockfile {
        bytes: render_reviewed_lock(&reviewed_entries)?,
        semantic,
    })
}

pub(in crate::scenario) fn cache_graph(lockfile: &Lockfile) -> Vec<ResolvedProjection> {
    lockfile
        .packages
        .iter()
        .map(|entry| ResolvedProjection {
            name: entry.name.clone(),
            version: entry.version.clone(),
            commit: entry.commit.clone(),
            source: entry.source.clone(),
            dependencies: entry.dependencies.clone(),
        })
        .collect()
}
