use std::path::{Path, PathBuf};

use acacia_editor::project_paths::project_relative_path;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};

use crate::editor_services::EditorServices;

enum Target {
    Import,
    Move { id: String, source: String },
    SaveWorld { document: String, roots: Vec<String> },
}

pub struct FileSelection {
    pub directory: PathBuf,
    pub filename: String,
    target: Target,
}

impl FileSelection {
    pub fn import(session: &EditorSession) -> Option<Self> {
        Self::new(session, String::new(), Target::Import)
    }

    pub fn move_asset(session: &EditorSession) -> Option<Self> {
        let snapshot = session.snapshot();
        let asset = snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.selected_asset_id)?;
        Self::new(
            session,
            asset.name.clone(),
            Target::Move {
                id: asset.id.clone(),
                source: asset.path.clone(),
            },
        )
    }

    pub fn save_world(session: &EditorSession) -> Option<Self> {
        let document = session.world_document_path()?.to_owned();
        let filename = save_world_filename(Some(&document));
        let roots = world_roots(session);
        Self::new(session, filename, Target::SaveWorld { document, roots })
    }

    fn new(session: &EditorSession, filename: String, target: Target) -> Option<Self> {
        (!session.project_path().is_empty()).then(|| Self {
            directory: PathBuf::from(session.project_path()),
            filename,
            target,
        })
    }

    /// Do what the file was picked for: start its import, or move the asset or
    /// save the world there. Call with no session borrow held.
    pub fn finish(self, services: &EditorServices, picked: &Path) -> EditorCommandResult {
        let stale = {
            let session = services.session().borrow();
            Path::new(session.project_path()) != self.directory || session.play_session_state().is_active()
        };
        if stale {
            return stale_selection();
        }
        let argument =
            project_relative_path(&self.directory, picked).unwrap_or_else(|| picked.to_string_lossy().into_owned());
        match self.target {
            Target::Import => services.start_asset_import(&[argument], false).result,
            Target::Move { id, source } => services.command(|session| {
                if !session
                    .snapshot()
                    .assets
                    .iter()
                    .any(|asset| asset.id == id && asset.path == source)
                {
                    return stale_selection();
                }
                session.move_asset(&id, &argument)
            }),
            Target::SaveWorld { document, roots } => services.command(|session| {
                if session.world_document_path() != Some(document.as_str()) || world_roots(session) != roots {
                    return stale_selection();
                }
                session.save_world_as(&argument)
            }),
        }
    }
}

fn world_roots(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .map(|node| node.id.clone())
        .collect()
}

pub fn save_world_filename(document: Option<&str>) -> String {
    document
        .map(|path| path.replace('\\', "/"))
        .and_then(|path| {
            path.rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "untitled.acacia".into())
}

fn stale_selection() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The file selection target changed; the operation was discarded.",
        "project",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console],
    )
}

#[cfg(test)]
#[path = "tests/file_selection.rs"]
mod tests;

/// Resolve the currently selected asset into its project-relative path and the
/// absolute path on disk (`project_root` joined with it). Returns `None` when no
/// asset is selected, so the Open / Reveal handlers can no-op silently. The
/// relative path is kept for the console message; the absolute path is what the
/// OS integration (`opener`) is handed.
pub fn selected_asset_paths(session: &EditorSession) -> Option<(String, PathBuf)> {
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
    let absolute = asset_source_path(project_root, &relative);
    Some((relative, absolute))
}

pub fn asset_source_path(project_root: &Path, asset_path: &str) -> PathBuf {
    let source = asset_path.split_once('#').map_or(asset_path, |(source, _)| source);
    project_root.join(source)
}
