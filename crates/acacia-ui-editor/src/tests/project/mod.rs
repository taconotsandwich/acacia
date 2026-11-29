use super::*;
use crate::ui_document::html_spans::InsertPosition;
use acacia_editor::project::{EditorProjectError, refresh_project_assets};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;
use std::path::{Path, PathBuf};
fn write_ui_test_project_manifest(project_dir: &Path) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
}

fn project_import_service_for_project(
    project: &Path,
) -> Result<ProjectImportService, EditorProjectError> {
    crate::initialize_editor_registry();
    let (mut session, _) = EditorSession::open_project(project)?;
    session
        .edit_context()
        .project(|service, _| Ok(service.clone()))
}
mod element_edits;
mod ui_document_composition;
mod ui_document_css;
