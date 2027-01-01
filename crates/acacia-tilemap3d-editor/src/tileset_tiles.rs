//! The tiles of an imported Tileset3D, with their validated mesh parts, as
//! the engine's Tilemap3D loads them.

use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_editor::host::route_args::string_arg;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_tilemap3d::{Tileset3D, Tileset3DLoader};
use serde_json::{Value, json};

pub(crate) fn answer(
    project_path: &str,
    request: &EditorHostRequest,
    report_failed_load: &mut dyn FnMut(FailedLoad),
) -> EditorHostResponse {
    let result = string_arg(request, "id").and_then(|id| {
        read(project_path, &id, report_failed_load)
            .map_err(|error| EditorHostResponse::error(EditorHostErrorKind::Asset, error))
    });
    match result {
        Ok(value) => EditorHostResponse::success(Some(value.into())),
        Err(response) => response,
    }
}

pub(crate) fn load_tileset(
    project_path: &str,
    id: &str,
    report_failed_load: &mut dyn FnMut(FailedLoad),
) -> Result<Tileset3D, String> {
    if project_path.is_empty() {
        return Err("No project is open".into());
    }
    let id: AssetId = id.parse().map_err(|error| format!("Invalid tileset id: {error}"))?;
    let store = ProjectImportStore::open(project_path).map_err(|error| error.to_string())?;
    let target = ImportTarget::default();
    let bytes = store
        .read_output(&target, id)
        .map_err(|error| error.to_string())?
        .ok_or("The tileset has no imported output")?;
    Tileset3DLoader
        .load(&bytes, &mut LoadContext::new(id))
        .map_err(|error| {
            let message = error.to_string();
            if let Some(failed) = store.failed_load(&target, id, message.as_str()) {
                report_failed_load(failed);
            }
            message
        })
}

fn read(project_path: &str, id: &str, report_failed_load: &mut dyn FnMut(FailedLoad)) -> Result<String, String> {
    let tileset = load_tileset(project_path, id, report_failed_load)?;
    let tiles = acacia_tilemap3d::engine::tileset_3d_tiles(&tileset)
        .iter()
        .map(|tile| {
            let auto_tile = tile.auto_tile.map_or(Value::Null, |at| {
                json!({
                    "set": at.set,
                    "terrain": acacia_tilemap3d::engine::inferred_auto_tile_terrain_3d(&at),
                })
            });
            json!({
                "id": tile.id, "name": tile.name, "preview": tile.preview.to_string(),
                "parts": tile.parts.iter().map(|part| json!({
                    "mesh": part.mesh.to_string(), "material": part.material.to_string(),
                    "transform": glam::Mat4::from(part.transform).to_cols_array(),
                })).collect::<Vec<_>>(),
                "autoTile": auto_tile,
            })
        })
        .collect::<Vec<_>>();
    let auto_tile_sets = acacia_tilemap3d::engine::tileset_3d_auto_tile_sets(&tileset)
        .iter()
        .enumerate()
        .map(|(index, set)| {
            let terrains = set
                .terrains
                .iter()
                .enumerate()
                .map(|(terrain_index, terrain)| {
                    json!({
                        "index": terrain_index,
                        "name": terrain.name,
                        "color": [terrain.color.r(), terrain.color.g(), terrain.color.b(), terrain.color.a()],
                    })
                })
                .collect::<Vec<_>>();
            json!({
                "index": index,
                "name": set.name,
                "mode": acacia_tilemap3d::engine::auto_tile_mode_name_3d(set.mode),
                "terrains": terrains,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "tiles": tiles, "autoTileSets": auto_tile_sets }).to_string())
}
