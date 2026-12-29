//! The tiles of an imported `Tileset2D`, paired with their atlas sprite names
//! and `Sprite` asset ids for palette thumbnails.

use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_editor::host::route_args::string_arg;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, StoredAtlasEntry, StoredTextureAtlas, decode_stored};
use acacia_tilemap::Tileset2DLoader;
use serde_json::json;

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

fn read(project_path: &str, id: &str, report_failed_load: &mut dyn FnMut(FailedLoad)) -> Result<String, String> {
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
    let tileset = Tileset2DLoader
        .load(&bytes, &mut LoadContext::new(id))
        .map_err(|error| {
            let message = error.to_string();
            if let Some(failed) = store.failed_load(&target, id, message.as_str()) {
                report_failed_load(failed);
            }
            message
        })?;
    let atlas_id = acacia_tilemap::engine::tilemap2d::tileset_2d_atlas(&tileset).id();
    let atlas_sprites: Vec<StoredAtlasEntry> = if atlas_id == AssetId::NIL {
        Vec::new()
    } else if let Some(atlas_bytes) = store
        .read_output(&target, atlas_id)
        .map_err(|error| error.to_string())?
    {
        decode_stored::<StoredTextureAtlas>(&atlas_bytes)
            .map_err(|error| {
                let message = error.to_string();
                if let Some(failed) = store.failed_load(&target, atlas_id, message.as_str()) {
                    report_failed_load(failed);
                }
                message
            })?
            .sprites
    } else {
        Vec::new()
    };
    let tiles = acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)
        .iter()
        .enumerate()
        .map(|(index, tile)| {
            let entry = atlas_sprites
                .get(index)
                .filter(|candidate| candidate.rect == tile.sprite_rect)
                .or_else(|| {
                    atlas_sprites
                        .iter()
                        .find(|candidate| candidate.rect == tile.sprite_rect)
                });
            let name = entry
                .map(|sprite| sprite.name.as_str())
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Tile {index}"));
            let preview = entry.map(|sprite| sprite.sprite_id).unwrap_or(AssetId::NIL);
            let min = tile.sprite_rect.min();
            let size = tile.sprite_rect.max() - min;
            json!({
                "id": index,
                "name": name,
                "preview": preview.to_string(),
                "spriteRect": [min.x, min.y, size.x, size.y],
            })
        })
        .collect::<Vec<_>>();
    let tile_size = tileset.tile_size();
    Ok(json!({
        "tiles": tiles,
        "tileSize": [tile_size.x, tile_size.y],
        "pixelsPerUnit": DEFAULT_PIXELS_PER_UNIT,
    })
    .to_string())
}
