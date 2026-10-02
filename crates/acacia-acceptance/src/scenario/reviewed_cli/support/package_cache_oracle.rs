use std::{collections::BTreeSet, fs, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    git_process::{run_git_line, run_git_output, run_git_text},
    local_registry::registry_git_config,
    package_checkout_oracle::require_package_lock_file,
    packages::ResolvedProjection,
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(in crate::scenario) struct CacheRepositoryProjection {
    pub(in crate::scenario) name: String,
    pub(in crate::scenario) directory: String,
    pub(in crate::scenario) origin: String,
    pub(in crate::scenario) tag: String,
    pub(in crate::scenario) tag_commit: String,
    pub(in crate::scenario) head_commit: String,
    pub(in crate::scenario) bare: bool,
    pub(in crate::scenario) refs: Vec<String>,
    pub(in crate::scenario) reachable_objects: Vec<String>,
}

pub(in crate::scenario) fn inspect_cache_repositories(
    workspace_root: &Path,
    root: &Path,
    reviewed_graph: &[ResolvedProjection],
) -> Result<Vec<CacheRepositoryProjection>, String> {
    inspect_cache_repositories_at_boundary(workspace_root, workspace_root, root, reviewed_graph)
}

pub(in crate::scenario) fn inspect_cache_repositories_at_boundary(
    ownership_root: &Path,
    repository_root: &Path,
    root: &Path,
    reviewed_graph: &[ResolvedProjection],
) -> Result<Vec<CacheRepositoryProjection>, String> {
    let ownership_root = ownership_root
        .canonicalize()
        .map_err(|error| format!("canonicalize package-cache ownership root: {error}"))?;
    let repository_root = repository_root
        .canonicalize()
        .map_err(|error| format!("canonicalize package-cache repository root: {error}"))?;
    if !repository_root.starts_with(&ownership_root) {
        return Err(format!(
            "package repository root {} escapes scenario {}",
            repository_root.display(),
            ownership_root.display()
        ));
    }
    let metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("inspect scenario-owned package cache root: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "scenario-owned package cache root {} is not one real directory",
            root.display()
        ));
    }
    let root = root
        .canonicalize()
        .map_err(|error| format!("canonicalize scenario-owned package cache: {error}"))?;
    if !root.starts_with(&ownership_root) {
        return Err(format!(
            "package cache {} escapes scenario {}",
            root.display(),
            ownership_root.display()
        ));
    }
    let reviewed = reviewed_cache_repositories(&repository_root, reviewed_graph)?;
    // acacia-pkg serializes each repository through a `<directory>.lock` file
    // beside it and keeps that file after the lock is released.
    let mut entries = read_bounded_cache_entries(&root, 2 * reviewed.len())?;
    entries.sort_by_key(fs::DirEntry::file_name);
    let expected_locks = reviewed
        .iter()
        .map(|entry| format!("{}.lock", entry.directory))
        .collect::<BTreeSet<_>>();
    let expected_entries = reviewed
        .iter()
        .map(|entry| entry.directory.clone())
        .chain(expected_locks.iter().cloned())
        .collect::<BTreeSet<_>>();
    let observed_entries = entries
        .iter()
        .map(|entry| {
            entry
                .file_name()
                .into_string()
                .map_err(|_| "scenario-owned package cache name is not UTF-8".to_owned())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if observed_entries != expected_entries {
        return Err(format!(
            "package cache entries differ: expected {expected_entries:?}, observed \
             {observed_entries:?}"
        ));
    }
    let registry_repository = repository_root.join(".c11-local-registry").join(
        reviewed_graph
            .first()
            .ok_or_else(|| "reviewed package graph is empty".to_owned())?
            .name
            .as_str(),
    );
    let git_config = registry_git_config(&registry_repository)?;
    let mut observed = Vec::new();
    for entry in &entries {
        let directory = entry
            .file_name()
            .into_string()
            .map_err(|_| "scenario-owned package cache name is not UTF-8".to_owned())?;
        if expected_locks.contains(&directory) {
            require_package_lock_file(&entry.path(), "scenario-owned package cache lock")?;
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("inspect scenario-owned package cache entry: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "scenario-owned package cache entry {} is not a real directory",
                entry.path().display()
            ));
        }
        let expected = reviewed
            .iter()
            .find(|expected| expected.directory == directory)
            .ok_or_else(|| format!("package cache entry `{directory}` is not reviewed"))?;
        let repository = entry.path();
        let bare = run_git_line(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "rev-parse",
                "--is-bare-repository",
            ],
            &format!("inspect bare package cache {}", repository.display()),
        )?;
        let origin = run_git_line(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "config",
                "--get",
                "remote.origin.url",
            ],
            &format!("inspect package cache origin {}", repository.display()),
        )?;
        let tag_commit = run_git_line(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "rev-parse",
                "--verify",
                &format!("refs/tags/{}^{{commit}}", expected.tag),
            ],
            &format!("inspect package cache tag {}", repository.display()),
        )?;
        let head_commit = run_git_line(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "rev-parse",
                "--verify",
                "HEAD^{commit}",
            ],
            &format!("inspect package cache HEAD {}", repository.display()),
        )?;
        let refs = git_lines(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "for-each-ref",
                "--format=%(refname) %(objectname)",
            ],
            &format!("inspect package cache refs {}", repository.display()),
        )?;
        let reachable_objects = git_lines(
            &repository,
            &git_config,
            &[
                "-c",
                "safe.bareRepository=all",
                "rev-list",
                "--objects",
                "--all",
            ],
            &format!(
                "inspect package cache reachable objects {}",
                repository.display()
            ),
        )?;
        require_git_integrity(&repository, &git_config)?;
        observed.push(CacheRepositoryProjection {
            name: expected.name.clone(),
            directory,
            origin,
            tag: expected.tag.clone(),
            tag_commit,
            head_commit,
            bare: bare == "true",
            refs,
            reachable_objects,
        });
    }
    Ok(observed)
}

pub(in crate::scenario) fn require_cache_boundary_absent(
    ownership_root: &Path,
    root: &Path,
) -> Result<(), String> {
    let ownership_root = ownership_root
        .canonicalize()
        .map_err(|error| format!("canonicalize package-cache ownership root: {error}"))?;
    if !root.is_absolute() {
        return Err(format!(
            "package cache boundary {} is not absolute",
            root.display()
        ));
    }
    let parent = root
        .parent()
        .ok_or_else(|| "package cache boundary has no parent directory".to_owned())?
        .canonicalize()
        .map_err(|error| format!("canonicalize package cache parent: {error}"))?;
    if !parent.starts_with(&ownership_root) {
        return Err(format!(
            "package cache parent {} escapes scenario {}",
            parent.display(),
            ownership_root.display()
        ));
    }
    match fs::symlink_metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("inspect package cache absence: {error}")),
        Ok(metadata) => {
            let kind = if metadata.file_type().is_symlink() {
                "symlink"
            } else if metadata.is_dir() {
                "directory"
            } else if metadata.is_file() {
                "file"
            } else {
                "special entry"
            };
            Err(format!(
                "package cycle published a Git cache {kind} at {}",
                root.display()
            ))
        }
    }
}

fn read_bounded_cache_entries(
    root: &Path,
    maximum_entries: usize,
) -> Result<Vec<fs::DirEntry>, String> {
    let mut entries = Vec::new();
    for entry in
        fs::read_dir(root).map_err(|error| format!("read scenario-owned package cache: {error}"))?
    {
        if entries.len() == maximum_entries {
            return Err(format!(
                "scenario-owned package cache contains more than the exact \
                 {maximum_entries}-entry reviewed bound"
            ));
        }
        entries.push(
            entry.map_err(|error| format!("read scenario-owned package cache entry: {error}"))?,
        );
    }
    Ok(entries)
}

pub(in crate::scenario) fn reviewed_cache_repositories(
    workspace_root: &Path,
    graph: &[ResolvedProjection],
) -> Result<Vec<CacheRepositoryProjection>, String> {
    graph
        .iter()
        .map(|entry| {
            let repository = workspace_root.join(".c11-local-registry").join(&entry.name);
            let git_config = registry_git_config(&repository)?;
            let origin = repository.to_str().ok_or_else(|| {
                format!(
                    "reviewed package repository path is not UTF-8: {}",
                    repository.display()
                )
            })?;
            let refs = git_lines(
                &repository,
                &git_config,
                &["for-each-ref", "--format=%(refname) %(objectname)"],
                &format!("inspect reviewed package refs {}", repository.display()),
            )?;
            let reachable_objects = git_lines(
                &repository,
                &git_config,
                &["rev-list", "--objects", "--all"],
                &format!(
                    "inspect reviewed package reachable objects {}",
                    repository.display()
                ),
            )?;
            require_git_integrity(&repository, &git_config)?;
            Ok(CacheRepositoryProjection {
                name: entry.name.clone(),
                directory: format!("{}-{}", entry.name, reviewed_cache_url_hash(origin)),
                origin: origin.to_owned(),
                tag: format!("v{}", entry.version),
                tag_commit: entry.commit.clone(),
                head_commit: entry.commit.clone(),
                bare: true,
                refs,
                reachable_objects,
            })
        })
        .collect()
}

fn git_lines(
    repository: &Path,
    git_config: &Path,
    arguments: &[&str],
    description: &str,
) -> Result<Vec<String>, String> {
    let text = run_git_text(repository, git_config, arguments, description)?;
    if text.is_empty() {
        return Ok(Vec::new());
    }
    if text.contains('\r') {
        return Err(format!("{description} returned non-canonical line endings"));
    }
    let mut lines = text.split('\n').map(str::to_owned).collect::<Vec<String>>();
    if lines.iter().any(String::is_empty) {
        return Err(format!("{description} returned an empty record"));
    }
    lines.sort();
    Ok(lines)
}

fn require_git_integrity(repository: &Path, git_config: &Path) -> Result<(), String> {
    let (stdout, stderr) = run_git_output(
        repository,
        git_config,
        &[
            "-c",
            "safe.bareRepository=all",
            "fsck",
            "--full",
            "--strict",
            "--no-reflogs",
            "--unreachable",
            "--no-progress",
        ],
        &format!("validate package cache integrity {}", repository.display()),
    )?;
    require_clean_git_integrity_output(repository, &stdout, &stderr)
}

fn require_clean_git_integrity_output(
    repository: &Path,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<(), String> {
    if stdout.is_empty() && stderr.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "package cache {} failed strict full Git integrity: stdout={}; stderr={}",
            repository.display(),
            String::from_utf8_lossy(stdout).trim(),
            String::from_utf8_lossy(stderr).trim()
        ))
    }
}

pub(in crate::scenario) fn require_cache_repositories(
    observed: &[CacheRepositoryProjection],
    reviewed: &[CacheRepositoryProjection],
) -> Result<(), String> {
    if observed == reviewed {
        Ok(())
    } else {
        Err(format!(
            "package cache identity differs:\nreviewed {reviewed:#?}\nobserved {observed:#?}"
        ))
    }
}

fn reviewed_cache_url_hash(url: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in url.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")[..8].to_owned()
}

#[cfg(test)]
#[path = "../../../tests/scenario/reviewed_cli/support/package_cache_oracle/mod.rs"]
mod tests;
