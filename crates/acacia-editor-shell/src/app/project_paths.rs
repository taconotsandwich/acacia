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
