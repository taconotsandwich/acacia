//! The tiles of an imported Tileset3D, with their validated mesh parts, as
//! the engine's Tilemap3D loads them.

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_editor::host::route_args::string_arg;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_tilemap::tilemap3d::Tileset3DLoader;
use serde_json::json;

pub(crate) fn answer(session: &EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let result = string_arg(request, "id").and_then(|id| {
        read(session, &id).map_err(|error| EditorHostResponse::error(EditorHostErrorKind::Asset, error))
    });
    match result {
        Ok(value) => EditorHostResponse::success(Some(value.into())),
        Err(response) => response,
    }
}

/// A tileset whose imported output does not decode is reported to the
/// session, for the import service to import it again from source.
fn read(session: &EditorSession, id: &str) -> Result<String, String> {
    if session.project_path().is_empty() {
        return Err("No project is open".into());
    }
    let id: AssetId = id.parse().map_err(|error| format!("Invalid tileset id: {error}"))?;
    let store = ProjectImportStore::open(session.project_path()).map_err(|error| error.to_string())?;
    let target = ImportTarget::default();
    let bytes = store
        .read_output(&target, id)
        .map_err(|error| error.to_string())?
        .ok_or("The tileset has no imported output")?;
    let tileset = Tileset3DLoader
        .load(&bytes, &mut LoadContext::new(id))
        .map_err(|error| {
            let message = error.to_string();
            if let Some(failed) = store.failed_load(&target, id, message.as_str()) {
                session.editor_state().report_failed_load(failed);
            }
            message
        })?;
    let tiles = tileset
        .tiles()
        .iter()
        .map(|tile| {
            json!({
                "id": tile.id, "name": tile.name, "preview": tile.preview.to_string(),
                "parts": tile.parts.iter().map(|part| json!({
                    "mesh": part.mesh.to_string(), "material": part.material.to_string(),
                    "transform": glam::Mat4::from(part.transform).to_cols_array(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!(tiles).to_string())
}
