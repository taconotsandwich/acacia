use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

use acacia_validation::EvidenceDigest;

use super::artifact::PlatformFileArtifact;
use crate::bounded_file::read_bounded_nofollow_regular_file;

/// Reviewed C11 inventory bounds. The requested tree root is depth zero, so
/// `max_depth_below_root` permits at most 64 nested directory levels beneath it.
/// Every successful `read_dir` entry counts before it is stored or type-filtered.
/// Regular-file metadata lengths are summed before any file is opened or read.
/// These are harness safety ceilings, not product-format limits: 512 MiB per
/// file and 8 GiB aggregate leave substantial release WASM, ELF, JavaScript,
/// and asset headroom, while 65,536 entries and 64 levels keep traversal,
/// sorting, path storage, and recursion concretely bounded.
const MAX_PLATFORM_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;
pub(in crate::scenario) const REVIEWED_INVENTORY_LIMITS: InventoryLimits = InventoryLimits {
    max_depth_below_root: 64,
    max_encountered_entries: 65_536,
    max_regular_file_bytes: 8 * 1024 * 1024 * 1024,
};

#[derive(Clone, Copy)]
pub(in crate::scenario) struct InventoryLimits {
    pub(in crate::scenario) max_depth_below_root: usize,
    pub(in crate::scenario) max_encountered_entries: u64,
    pub(in crate::scenario) max_regular_file_bytes: u64,
}

#[derive(Default)]
pub(in crate::scenario) struct InventoryBudget {
    encountered_entries: u64,
    regular_file_bytes: u64,
}

pub(in crate::scenario) fn read_bounded_artifact_file(
    path: &Path,
    expected_length: Option<u64>,
) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(
        path,
        "platform artifact",
        MAX_PLATFORM_ARTIFACT_BYTES,
        expected_length,
    )
    .map_err(|error| error.to_string())
}

pub(in crate::scenario) fn capture_tree(
    workspace_root: &Path,
    tree_root: &Path,
) -> Result<Vec<PlatformFileArtifact>, String> {
    capture_tree_with_limits(workspace_root, tree_root, REVIEWED_INVENTORY_LIMITS)
}

fn capture_tree_with_limits(
    workspace_root: &Path,
    tree_root: &Path,
    limits: InventoryLimits,
) -> Result<Vec<PlatformFileArtifact>, String> {
    let named_tree_root = fs::symlink_metadata(tree_root)
        .map_err(|error| format!("inspect platform artifact tree root: {error}"))?;
    if named_tree_root.file_type().is_symlink() || !named_tree_root.is_dir() {
        return Err(format!(
            "platform artifact tree {} must be one real directory",
            tree_root.display()
        ));
    }
    let workspace_root = workspace_root
        .canonicalize()
        .map_err(|error| format!("canonicalize platform workspace: {error}"))?;
    let tree_root = tree_root
        .canonicalize()
        .map_err(|error| format!("canonicalize platform artifact tree: {error}"))?;
    if !tree_root.starts_with(&workspace_root) {
        return Err(format!(
            "platform artifact tree {} escapes workspace {}",
            tree_root.display(),
            workspace_root.display()
        ));
    }

    let mut files = Vec::new();
    let mut budget = InventoryBudget::default();
    collect_files(
        &workspace_root,
        &tree_root,
        0,
        limits,
        &mut budget,
        &mut files,
    )?;
    files.sort();
    let mut seen = BTreeSet::new();
    for file in &files {
        if !seen.insert(file.path.as_str()) {
            return Err(format!(
                "platform artifact inventory repeats path `{}`",
                file.path
            ));
        }
    }
    Ok(files)
}

pub(in crate::scenario) fn validate_tree(
    workspace_root: &Path,
    relative_root: &str,
    expected: &[PlatformFileArtifact],
) -> Result<PathBuf, String> {
    let root = workspace_root.join(strict_relative_path(relative_root)?);
    let actual = capture_tree(workspace_root, &root)?;
    if actual != expected {
        return Err(format!(
            "platform artifact inventory under `{relative_root}` differs:\nexpected {expected:#?}\nobserved {actual:#?}"
        ));
    }
    Ok(root)
}

pub(in crate::scenario) fn relative_to_workspace(
    workspace_root: &Path,
    path: &Path,
) -> Result<String, String> {
    let relative = path.strip_prefix(workspace_root).map_err(|_| {
        format!(
            "platform artifact {} is not beneath workspace {}",
            path.display(),
            workspace_root.display()
        )
    })?;
    normalized_relative(relative)
}

pub(in crate::scenario) fn strict_relative_path(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err("platform artifact path must not be empty".to_owned());
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "platform artifact path `{value}` is not a strict relative path"
        ));
    }
    Ok(path.to_owned())
}

pub(in crate::scenario) fn file<'a>(
    files: &'a [PlatformFileArtifact],
    path: &str,
) -> Result<&'a PlatformFileArtifact, String> {
    files
        .iter()
        .find(|file| file.path == path)
        .ok_or_else(|| format!("platform artifact inventory is missing `{path}`"))
}

pub(in crate::scenario) fn read_file(
    workspace_root: &Path,
    artifact: &PlatformFileArtifact,
) -> Result<Vec<u8>, String> {
    let path = workspace_root.join(strict_relative_path(&artifact.path)?);
    let bytes = read_bounded_artifact_file(&path, Some(artifact.byte_length))?;
    let digest = EvidenceDigest::from_bytes(&bytes);
    if digest != artifact.digest {
        return Err(format!(
            "platform artifact {} digest {digest} differs from recorded {}",
            path.display(),
            artifact.digest
        ));
    }
    Ok(bytes)
}

pub(in crate::scenario) fn paths(files: &[PlatformFileArtifact]) -> BTreeSet<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

fn collect_files(
    workspace_root: &Path,
    directory: &Path,
    depth_below_root: usize,
    limits: InventoryLimits,
    budget: &mut InventoryBudget,
    files: &mut Vec<PlatformFileArtifact>,
) -> Result<(), String> {
    require_inventory_depth(depth_below_root, limits)?;
    let metadata = fs::symlink_metadata(directory)
        .map_err(|error| format!("inspect platform artifact tree: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "platform artifact tree {} must be one real directory",
            directory.display()
        ));
    }

    let mut entries = Vec::new();
    for entry in
        fs::read_dir(directory).map_err(|error| format!("read platform artifact tree: {error}"))?
    {
        let entry = entry.map_err(|error| format!("read platform artifact entry: {error}"))?;
        budget.encounter_entry(limits)?;
        entries.push(entry);
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("inspect platform artifact: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "platform artifact tree contains symlink {}",
                path.display()
            ));
        }
        if metadata.is_dir() {
            let child_depth = next_inventory_depth(depth_below_root)?;
            collect_files(workspace_root, &path, child_depth, limits, budget, files)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(format!(
                "platform artifact tree contains non-file {}",
                path.display()
            ));
        }
        budget.include_regular_file(metadata.len(), limits)?;
        let bytes = read_bounded_artifact_file(&path, Some(metadata.len()))?;
        files.push(PlatformFileArtifact {
            path: relative_to_workspace(workspace_root, &path)?,
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(&bytes),
        });
    }
    Ok(())
}

pub(in crate::scenario) fn next_inventory_depth(depth_below_root: usize) -> Result<usize, String> {
    depth_below_root
        .checked_add(1)
        .ok_or_else(|| "platform artifact inventory depth arithmetic overflowed".to_owned())
}

impl InventoryBudget {
    pub(in crate::scenario) fn encounter_entry(
        &mut self,
        limits: InventoryLimits,
    ) -> Result<(), String> {
        let next = self.encountered_entries.checked_add(1).ok_or_else(|| {
            "platform artifact inventory entry count arithmetic overflowed".to_owned()
        })?;
        if next > limits.max_encountered_entries {
            return Err(format!(
                "platform artifact inventory encountered {next} entries, exceeding reviewed limit {}",
                limits.max_encountered_entries
            ));
        }
        self.encountered_entries = next;
        Ok(())
    }

    pub(in crate::scenario) fn include_regular_file(
        &mut self,
        byte_length: u64,
        limits: InventoryLimits,
    ) -> Result<(), String> {
        let next = self
            .regular_file_bytes
            .checked_add(byte_length)
            .ok_or_else(|| {
                "platform artifact inventory aggregate byte arithmetic overflowed".to_owned()
            })?;
        if next > limits.max_regular_file_bytes {
            return Err(format!(
                "platform artifact inventory regular-file bytes {next} exceed reviewed limit {}",
                limits.max_regular_file_bytes
            ));
        }
        self.regular_file_bytes = next;
        Ok(())
    }
}

pub(in crate::scenario) fn require_inventory_depth(
    depth_below_root: usize,
    limits: InventoryLimits,
) -> Result<(), String> {
    if depth_below_root > limits.max_depth_below_root {
        return Err(format!(
            "platform artifact inventory depth {depth_below_root} exceeds reviewed limit {}",
            limits.max_depth_below_root
        ));
    }
    Ok(())
}

fn normalized_relative(path: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            return Err(format!(
                "platform artifact path {} is not strictly relative",
                path.display()
            ));
        };
        parts.push(
            part.to_str()
                .ok_or_else(|| {
                    format!(
                        "platform artifact path {} is not valid UTF-8",
                        path.display()
                    )
                })?
                .to_owned(),
        );
    }
    if parts.is_empty() {
        return Err("platform artifact file path must not be empty".to_owned());
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
#[path = "../../../tests/scenario/reviewed_cli/support/inventory/mod.rs"]
mod tests;
