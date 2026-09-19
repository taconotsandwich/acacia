use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_editor::session::EditorSession;

/// Resolve the currently selected asset into its project-relative path and the
/// absolute path on disk (`project_root` joined with it). Returns `None` when no
/// asset is selected, so the Open / Reveal handlers can no-op silently. The
/// relative path is kept for the console message; the absolute path is what the
/// OS integration (`opener`) is handed.
pub(super) fn selected_asset_paths(
    session: &Rc<RefCell<EditorSession>>,
) -> Option<(String, PathBuf)> {
    let session = session.borrow();
    if session.project_path().is_empty() {
        return None;
    }
    let project_root = Path::new(session.project_path());
    let snapshot = session.snapshot();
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

/// Default the New Project dialog's location field to the folder containing the
/// current project, so a freshly created project lands as a sibling of the open
/// one. Falls back to the project root itself when it has no parent (e.g. a
/// drive root). The caller supplies its native default when no project is open.
pub(super) fn default_new_project_location(project_root: &Path) -> PathBuf {
    project_root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| project_root.to_path_buf())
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
