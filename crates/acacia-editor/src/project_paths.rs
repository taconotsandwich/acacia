use crate::asset_tree::{asset_parent_folder, immediate_child_folder};
use crate::state::AssetEntry;
use std::path::Path;

/// Whether `candidate` resolves to the same project directory as the currently
/// open one. Canonicalizes both so a recents entry (already canonical) matches a
/// loaded root reported as a symlinked/relative path; falls back to a plain path
/// comparison when canonicalization fails (e.g. the path no longer exists), so a
/// missing project is simply treated as "not the current one" and the caller's
/// validation step reports it.
pub fn project_path_matches_current(candidate: &Path, current: &Path) -> bool {
    let resolved_candidate = candidate.canonicalize();
    let resolved_current = current.canonicalize();
    match (resolved_candidate, resolved_current) {
        (Ok(a), Ok(b)) => a == b,
        _ => candidate == current,
    }
}

/// Pick a collision-free asset stem under the fixed target `folder` (the
/// prefix-less stored form, e.g. `"materials"`). The "Create" menu calls
/// `session.create_*` with a default name, and none of those methods uniquify --
/// a name clash returns `AssetPathExists`. This scans the registered `assets`
/// for immediate children of `folder` and returns the first of `base`, `base2`,
/// `base3`, ... whose stem is unused. Comparison is case-insensitive so the
/// default name does not clash on case-insensitive filesystems.
pub fn unique_asset_stem(assets: &[AssetEntry], folder: &str, base: &str) -> String {
    let prefix = format!("assets/{folder}/");
    let taken: std::collections::HashSet<String> = assets
        .iter()
        .filter_map(|asset| asset.path.strip_prefix(&prefix))
        .filter(|rest| !rest.contains('/'))
        .map(|file| {
            file.rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or(file)
                .to_ascii_lowercase()
        })
        .collect();
    let mut index = 1u32;
    loop {
        let candidate = if index == 1 {
            base.to_string()
        } else {
            format!("{base}{index}")
        };
        if !taken.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

/// Normalize a node name into a valid node-asset file stem: drop the path /
/// extension separators (`/`, `\`, `.`) the asset writer would choke on, collapse
/// the surrounding whitespace, and fall back to `"NodeAsset"` when nothing usable
/// remains. The caller still uniquifies the result against `assets/node-assets/`.
pub fn node_asset_stem(node_name: &str) -> String {
    let cleaned: String = node_name
        .chars()
        .filter(|ch| !matches!(ch, '/' | '\\' | '.'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "NodeAsset".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Pick a collision-free folder name under `parent` (prefix-less stored form).
/// New folders are derived from asset paths, so this scans the registered
/// `assets` for the immediate child folder segments of `parent` and returns the
/// first of `base`, `base2`, ... that is unused (case-insensitive).
pub fn unique_folder_name(assets: &[AssetEntry], parent: &str, base: &str) -> String {
    let taken: std::collections::HashSet<String> = assets
        .iter()
        .filter_map(|asset| immediate_child_folder(parent, &asset_parent_folder(&asset.path)))
        .filter_map(|child| {
            child
                .rsplit_once('/')
                .map(|(_, name)| name.to_string())
                .or(Some(child))
        })
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mut index = 1u32;
    loop {
        let candidate = if index == 1 {
            base.to_string()
        } else {
            format!("{base}{index}")
        };
        if !taken.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

/// Convert an absolute path chosen via the native dialog into a project-relative,
/// forward-slashed string, or None if it falls outside `project_root`.
pub fn project_relative_path(project_root: &Path, picked: &Path) -> Option<String> {
    let resolved_root = project_root.canonicalize().ok();
    let resolved_picked = resolved_root
        .as_ref()
        .and_then(|_| resolve_selection_path(picked));
    let relative = match resolved_root.as_deref() {
        Some(root) => resolved_picked.as_deref()?.strip_prefix(root).ok()?,
        None => picked.strip_prefix(project_root).ok()?,
    };
    relative
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        .then(|| relative.to_string_lossy().replace('\\', "/"))
}

fn resolve_selection_path(picked: &Path) -> Option<std::path::PathBuf> {
    for ancestor in picked.ancestors() {
        match ancestor.canonicalize() {
            Ok(path) => {
                let suffix = picked.strip_prefix(ancestor).ok()?;
                return suffix
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                    .then(|| path.join(suffix));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
#[path = "tests/project_paths.rs"]
mod tests;
