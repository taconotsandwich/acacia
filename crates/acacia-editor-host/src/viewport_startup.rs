use crate::world_view::WorldView;
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;
use std::path::Path;

pub fn project_supports_render(project_root: &Path) -> bool {
    let manifest = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest,
        Err(err) => {
            tracing::warn!("failed to load project manifest while checking render startup support: {err}");
            return true;
        }
    };
    match manifest.resolve_engine_packages() {
        Ok(packages) => packages.contains("acacia-rendering"),
        Err(err) => {
            tracing::warn!("failed to resolve project packages while checking render startup support: {err}");
            true
        }
    }
}

pub(crate) fn session_supports_render(session: &EditorSession) -> bool {
    let project = session.project_path();
    project.is_empty() || project_supports_render(Path::new(project))
}

#[derive(Debug, thiserror::Error)]
pub enum ViewportStartupError {
    #[error("failed to read ACACIA_EDITOR_WORLD_FILE: {0}")]
    ReadWorldOverride(#[source] std::io::Error),

    #[error("failed to parse ACACIA_EDITOR_WORLD_FILE: {0}")]
    ParseWorldOverride(#[source] acacia_node::NodeError),

    #[error("could not serialize the editor world: {0}")]
    SerializeWorld(#[source] acacia_editor::state::EditorStateError),

    #[error("failed to mount viewport project imports: {0}")]
    MountProjectImports(#[source] acacia_asset::AssetRegistryError),
}

/// Load the world to display in the viewport. Honors an
/// `ACACIA_EDITOR_WORLD_FILE` path override (a NodeFile `.toml`, handy for
/// dogfooding a specific node tree); otherwise serializes the editor's current
/// world from the session.
pub fn load_initial_world(session: &EditorSession) -> Result<Option<NodeFile>, ViewportStartupError> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_WORLD_FILE") {
        let text = std::fs::read_to_string(&path).map_err(ViewportStartupError::ReadWorldOverride)?;
        let world = acacia_node::parse_node_file(&text).map_err(ViewportStartupError::ParseWorldOverride)?;
        return Ok(Some(world));
    }
    match session.to_node_file() {
        Ok(world) => Ok(Some(world)),
        Err(acacia_editor::state::EditorStateError::NoWorldDocument) => Ok(None),
        Err(err) => Err(ViewportStartupError::SerializeWorld(err)),
    }
}

pub fn configure_viewport_project_assets(
    renderer: &mut dyn WorldView,
    project_root: &Path,
) -> Result<(), ViewportStartupError> {
    // Set the project root before mounting the import store so node-instance
    // resolution still knows the project even when the store cannot be mounted.
    renderer.set_project_root(project_root.to_path_buf());
    renderer
        .set_project_import_store(project_root.to_path_buf(), acacia_asset::ImportTarget::editor())
        .map_err(ViewportStartupError::MountProjectImports)?;
    Ok(())
}
