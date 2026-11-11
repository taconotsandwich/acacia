//! The scene view's 2D/3D mode. A project opens in the mode it renders until
//! the user picks one; the pick is then kept per project in global user
//! state, beside the dock layout, and the content never changes it.

use std::fs;
use std::io;
use std::path::Path;

use acacia_editor::project_capabilities::render_authoring_capabilities_for_project;
use acacia_paths::AcaciaPaths;

use crate::viewport_contract::ViewportViewMode;

const SCENE_VIEW_SCHEMA_V1: i64 = 1;

/// The mode a project's scene view opens in before the user picks one: 2D
/// for a project that enables 2D rendering without 3D, the rule that also
/// selects its Camera2D renderer, else 3D.
pub fn project_default(project_root: &Path) -> ViewportViewMode {
    match render_authoring_capabilities_for_project(project_root) {
        Ok((_, true, false)) => ViewportViewMode::D2,
        _ => ViewportViewMode::D3,
    }
}

/// The mode the user last picked for the project, or `Ok(None)` before any
/// pick. A file that is not a v1 scene view file is an error.
pub fn load(paths: &AcaciaPaths, project_root: &Path) -> io::Result<Option<ViewportViewMode>> {
    let path = paths.scene_view_file(project_root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let invalid = |detail: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("scene view state {}: {detail}", path.display()),
        )
    };
    let table: toml::Table = toml::from_str(&text).map_err(|error| invalid(error.to_string()))?;
    match table.get("schema").map(toml::Value::as_integer) {
        Some(Some(SCENE_VIEW_SCHEMA_V1)) => {}
        None => return Err(invalid("version is missing".to_string())),
        Some(Some(found)) => {
            return Err(invalid(format!(
                "unsupported version {found}; expected {SCENE_VIEW_SCHEMA_V1}"
            )));
        }
        Some(None) => return Err(invalid("version must be an integer".to_string())),
    }
    let mode = match table.get("mode").and_then(toml::Value::as_str) {
        Some("2d") => ViewportViewMode::D2,
        Some("3d") => ViewportViewMode::D3,
        other => return Err(invalid(format!("unknown mode {other:?}"))),
    };
    if table.len() != 2 {
        return Err(invalid("unknown fields".to_string()));
    }
    Ok(Some(mode))
}

/// Keep the user's pick for the project. The caller reports a failure; it
/// never undoes the switch.
pub fn save(paths: &AcaciaPaths, project_root: &Path, mode: ViewportViewMode) -> io::Result<()> {
    let path = paths.scene_view_file(project_root);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mode = match mode {
        ViewportViewMode::D2 => "2d",
        ViewportViewMode::D3 => "3d",
    };
    fs::write(
        path,
        format!("schema = {SCENE_VIEW_SCHEMA_V1}\nmode = \"{mode}\"\n"),
    )
}
