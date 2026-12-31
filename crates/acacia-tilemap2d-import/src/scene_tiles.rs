//! Scene tiles in a tileset source. A tile names the node asset the tilemap
//! spawns on its cells by an asset reference: an asset id or an asset key in
//! a descriptor and in a Tiled string property, a path beside the tileset
//! file in a Tiled file property. Analysis resolves each reference and
//! declares it a dependency of the import; the baked tileset names the asset
//! by id.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use acacia_asset::{AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest};
use acacia_core::AssetId;
use acacia_tilemap::tileset::StoredTileset2D;

use crate::tiled_object::PropertyValue;
use crate::tiled_tileset::TiledTileset;
use crate::tileset_settings::TileOverride;

/// The Tiled tile property that names a tile's scene.
pub(crate) const TILED_SCENE_PROPERTY: &str = "acacia.scene";
/// The Tiled tile property that says whether a tile draws its sprite.
pub(crate) const TILED_DRAW_PROPERTY: &str = "acacia.draw";

const NODE_FILE_EXTENSION: &str = ".acacia";

/// What a tileset source says of one tile's scene: the reference it names,
/// if any, and whether the tile still draws its sprite.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneTile {
    pub tile: u32,
    pub scene: Option<String>,
    pub draw: bool,
}

/// The scene tiles a descriptor's `[[tile]]` entries name.
pub(crate) fn descriptor_scene_tiles(tiles: &[TileOverride]) -> Vec<SceneTile> {
    tiles
        .iter()
        .filter(|tile| tile.scene.is_some() || tile.draw.is_some())
        .map(|tile| SceneTile {
            tile: u32::from(tile.id),
            scene: tile.scene.clone(),
            draw: tile.draw.unwrap_or(true),
        })
        .collect()
}

/// The scene tiles the tile properties of `tileset` name. A file property
/// is a path from `tileset_dir`, the folder of the file that holds the
/// tileset, and must lie below `asset_root`.
pub(crate) fn tiled_scene_tiles(
    tileset: &TiledTileset,
    tileset_dir: &Path,
    asset_root: &Path,
) -> Result<Vec<SceneTile>, AssetRegistryError> {
    let mut tiles = Vec::new();
    for tile in &tileset.tiles {
        let scene = match tile.properties.get(TILED_SCENE_PROPERTY) {
            None => None,
            Some(PropertyValue::String(reference)) if !reference.is_empty() => Some(reference.clone()),
            Some(PropertyValue::File(path)) if !path.is_empty() => {
                Some(file_reference(tile.id, path, tileset_dir, asset_root)?)
            }
            Some(other) => {
                return Err(AssetRegistryError::Import(format!(
                    "tile {}: {TILED_SCENE_PROPERTY} must be a nonempty string or file property, got {other:?}",
                    tile.id
                )));
            }
        };
        let draw = match tile.properties.get(TILED_DRAW_PROPERTY) {
            None => None,
            Some(PropertyValue::Bool(draw)) => Some(*draw),
            Some(other) => {
                return Err(AssetRegistryError::Import(format!(
                    "tile {}: {TILED_DRAW_PROPERTY} must be a bool property, got {other:?}",
                    tile.id
                )));
            }
        };
        if scene.is_some() || draw.is_some() {
            tiles.push(SceneTile {
                tile: tile.id,
                scene,
                draw: draw.unwrap_or(true),
            });
        }
    }
    Ok(tiles)
}

/// The project key of the file a Tiled file property names.
fn file_reference(tile: u32, path: &str, tileset_dir: &Path, asset_root: &Path) -> Result<String, AssetRegistryError> {
    let unresolved = |reason: String| {
        AssetRegistryError::Import(format!(
            "tile {tile}: {TILED_SCENE_PROPERTY} names the file '{path}', which {reason}"
        ))
    };
    let file = tileset_dir
        .join(path)
        .canonicalize()
        .map_err(|error| unresolved(format!("cannot be read: {error}")))?;
    let root = asset_root
        .canonicalize()
        .map_err(|error| unresolved(format!("has no asset root to lie below: {error}")))?;
    let relative = file
        .strip_prefix(&root)
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(|| unresolved(format!("is not below the asset root '{}'", root.display())))?
        .replace('\\', "/");
    AssetKey::project(format!("assets/{relative}"))
        .map(|key| key.as_str().to_owned())
        .map_err(|error| unresolved(format!("has no asset key: {error}")))
}

/// `analysis` with the scene of every tile in `tiles` resolved and recorded
/// as a dependency. A scene that names no asset of the project fails the
/// import, and so does a node file the importer can read that does not
/// hold exactly one root.
pub(crate) fn declare_scene_tiles(
    request: &ImportAnalyzeRequest,
    analysis: ImportAnalysis,
    tiles: &[SceneTile],
) -> Result<ImportAnalysis, AssetRegistryError> {
    let mut references = Vec::new();
    for tile in tiles {
        let Some(reference) = &tile.scene else {
            continue;
        };
        let scene = request.resolve_asset_reference(reference).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "tile {}: the scene '{reference}' names no asset in the project",
                tile.tile
            ))
        })?;
        if let Some(roots) = node_file_roots(request, scene)
            && roots != 1
        {
            return Err(AssetRegistryError::Import(format!(
                "tile {}: the scene '{reference}' has {roots} root nodes; a scene tile spawns exactly one",
                tile.tile
            )));
        }
        references.push(reference.clone());
    }
    Ok(analysis.with_resolved_asset_references(request, references)?)
}

/// How many root nodes the node file of `scene` holds, when `scene` is a
/// node file of the project that reads. An asset another importer makes,
/// a model or a map among them, is judged when the tilemap spawns it.
fn node_file_roots(request: &ImportAnalyzeRequest, scene: AssetId) -> Option<usize> {
    let key = request
        .asset_ids_by_key()
        .iter()
        .find_map(|(key, known)| (*known == scene).then_some(key))?;
    if key.scheme() != "project" || key.fragment().is_some() || !key.as_str().ends_with(NODE_FILE_EXTENSION) {
        return None;
    }
    let path = Path::new(request.asset_root()).join(key.path_without_scheme().strip_prefix("assets/")?);
    let text = fs::read_to_string(path).ok()?;
    let file = acacia_node::parse_node_file(&text).ok()?;
    Some(file.nodes.iter().filter(|node| node.parent.is_none()).count())
}

/// Write the scene and draw of each tile in `tiles` into `stored`, whose
/// tiles carry the ids of `tile_ids` in order, and return the scenes the
/// tileset now depends on.
pub(crate) fn store_scene_tiles(
    ctx: &ImportExecuteRequest,
    tiles: &[SceneTile],
    tile_ids: impl IntoIterator<Item = u32>,
    stored: &mut StoredTileset2D,
) -> Result<Vec<AssetId>, AssetRegistryError> {
    let by_tile: HashMap<u32, &SceneTile> = tiles.iter().map(|tile| (tile.tile, tile)).collect();
    let mut scenes = Vec::new();
    for (tile_id, stored_tile) in tile_ids.into_iter().zip(&mut stored.tiles) {
        let Some(tile) = by_tile.get(&tile_id) else {
            continue;
        };
        stored_tile.draw = tile.draw;
        let Some(reference) = &tile.scene else {
            continue;
        };
        let scene = ctx.resolve_asset_reference(reference).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "tile {tile_id}: the scene '{reference}' was not resolved during analysis"
            ))
        })?;
        stored_tile.scene = Some(scene);
        if !scenes.contains(&scene) {
            scenes.push(scene);
        }
    }
    Ok(scenes)
}

#[cfg(test)]
#[path = "tests/scene_tiles/mod.rs"]
mod tests;
