use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_editor::asset_tree::{asset_parent_folder, immediate_child_folder};
use acacia_editor::host::EditorHost;
use acacia_editor::state::AssetEntry;

/// Resolve the currently selected asset into its project-relative path and the
/// absolute path on disk (`project_root` joined with it). Returns `None` when no
/// asset is selected, so the Open / Reveal handlers can no-op silently. The
/// relative path is kept for the console message; the absolute path is what the
/// OS integration (`opener`) is handed.
pub(super) fn selected_asset_paths(
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Path,
) -> Option<(String, PathBuf)> {
    let snapshot = host.borrow().service().snapshot();
    let relative = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| asset.path.clone())?;
    if relative.is_empty() {
        return None;
    }
    let absolute = project_root.join(&relative);
    Some((relative, absolute))
}

/// Whether `candidate` resolves to the same project directory as the currently
/// open one. Canonicalizes both so a recents entry (already canonical) matches a
/// loaded root reported as a symlinked/relative path; falls back to a plain path
/// comparison when canonicalization fails (e.g. the path no longer exists), so a
/// missing project is simply treated as "not the current one" and the caller's
/// validation step reports it.
pub(super) fn project_path_matches_current(candidate: &Path, current: &Path) -> bool {
    let resolved_candidate = candidate.canonicalize();
    let resolved_current = current.canonicalize();
    match (resolved_candidate, resolved_current) {
        (Ok(a), Ok(b)) => a == b,
        _ => candidate == current,
    }
}

/// Launch a second editor process pointed at `project_root` via the
/// `ACACIA_EDITOR_PROJECT` env var, leaving the current window open (VS Code-style
/// open-in-new-window). The shell is structurally single-project -- the project
/// root is frozen into the action closures, viewport cache dirs, and dock layout
/// at startup -- so switching projects spawns a fresh process rather than
/// reloading this one. On a macOS app-bundle run `current_exe` resolves inside
/// the `.app`; spawning that bare binary is fine (it is what dev runs do).
pub(super) fn spawn_editor_for_project(project_root: &Path) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .env("ACACIA_EDITOR_PROJECT", project_root)
        .spawn()
        .map(|_child| ())
}

/// Default the New Project dialog's location field to the folder containing the
/// current project, so a freshly created project lands as a sibling of the open
/// one. Falls back to the project root itself when it has no parent (e.g. a
/// drive root), so the field is never empty (the editor always opens against a
/// real project directory).
pub(super) fn default_new_project_location(project_root: &Path) -> PathBuf {
    project_root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| project_root.to_path_buf())
}

/// Pick a collision-free asset stem under the fixed target `folder` (the
/// prefix-less stored form, e.g. `"materials"`). The "Create" menu calls
/// `service.create_*` with a default name, and none of those methods uniquify --
/// a name clash returns `AssetPathExists`. This scans the registered `assets`
/// for immediate children of `folder` and returns the first of `base`, `base2`,
/// `base3`, ... whose stem is unused. Comparison is case-insensitive so the
/// default name does not clash on case-insensitive filesystems.
pub(super) fn unique_asset_stem(assets: &[AssetEntry], folder: &str, base: &str) -> String {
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
pub(super) fn node_asset_stem(node_name: &str) -> String {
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
pub(super) fn unique_folder_name(assets: &[AssetEntry], parent: &str, base: &str) -> String {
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
pub(super) fn project_relative_path(project_root: &Path, picked: &Path) -> Option<String> {
    picked
        .strip_prefix(project_root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

/// Resolve the project-relative argument for "Open World" from a file the user
/// picked. Unlike asset import (which falls back to the absolute path so the
/// service can reject it with a console error), opening a world rejects an
/// outside-project pick up front and returns the message the console shows, so
/// the picked path never reaches `open_world` as an un-canonicalizable absolute.
pub(super) fn world_open_argument(project_root: &Path, picked: &Path) -> Result<String, String> {
    project_relative_path(project_root, picked).ok_or_else(|| {
        format!(
            "Open world failed: {} is outside the project.",
            picked.display()
        )
    })
}

/// The file name to seed the "Save World As" dialog with. Uses the current
/// document's file name (the last path segment of its project-relative path),
/// falling back to the default untitled world name when no document is open.
pub(super) fn save_world_as_filename_seed(document_path: Option<&str>) -> String {
    document_path
        .map(|path| path.replace('\\', "/"))
        .and_then(|path| {
            path.rsplit('/')
                .next()
                .map(str::to_string)
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "untitled.acacia".to_string())
}

pub(super) fn loaded_project_root(host: &Rc<RefCell<EditorHost>>) -> Option<PathBuf> {
    let path = host.borrow().service().project_path().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}
