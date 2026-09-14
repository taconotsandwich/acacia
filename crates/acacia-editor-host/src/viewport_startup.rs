use crate::viewport_contract::ViewportRenderer;
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;
use std::path::Path;

pub fn project_supports_render(project_root: &Path) -> bool {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(err) => {
            tracing::warn!(
                "failed to load project manifest while checking render startup support: {err}"
            );
            return true;
        }
    };
    match manifest.resolve_engine_packages() {
        Ok(packages) => packages.contains("acacia-rendering"),
        Err(err) => {
            tracing::warn!(
                "failed to resolve project packages while checking render startup support: {err}"
            );
            true
        }
    }
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the session.
pub fn load_initial_world(session: &EditorSession) -> Result<Option<NodeFile>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        let world = acacia_node::parse_node_file(&text)
            .map_err(|err| format!("failed to parse ACACIA_EDITOR_WORLD_FILE: {err}"))?;
        return Ok(Some(world));
    }
    match session.to_node_file() {
        Ok(world) => Ok(Some(world)),
        Err(err) => Err(format!("could not serialize the editor world: {err}")),
    }
}

pub fn configure_viewport_project_assets(
    renderer: &mut ViewportRenderer,
    project_root: &Path,
) -> Result<(), String> {
    renderer
        .set_project_import_store(
            project_root.to_path_buf(),
            acacia_asset::ImportTarget::editor(),
        )
        .map_err(|error| format!("failed to mount viewport project imports: {error}"))?;
    renderer.set_project_root(project_root.to_path_buf());
    Ok(())
}
