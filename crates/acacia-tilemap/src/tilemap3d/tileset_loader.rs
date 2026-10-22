//! Loader turning a baked [`StoredTileset3D`] into a validated [`Tileset3D`].
//!
//! Every part mesh, part material and collision mesh becomes a load
//! dependency, so a tileset is ready only once everything it draws is. The
//! preview image is editor-only and stays out of the runtime graph.

use std::collections::HashSet;

use acacia_core::{Asset, AssetId};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{Affine3A, Quat, Vec3};

use super::tileset::{
    StoredTileBox3D, StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D,
    TileBox3D, TileCollision3D, TileDef3D, TilePart3D, Tileset3D,
};

/// Loads baked `.acaciadata` tileset records into [`Tileset3D`].
pub struct Tileset3DLoader;

impl AssetLoader for Tileset3DLoader {
    type Asset = Tileset3D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Tileset3D, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredTileset3D = acacia_binary::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let tileset = tileset_from_stored(stored).map_err(AssetError::Deserialize)?;

        let mut seen = HashSet::new();
        for id in tileset.tiles().iter().flat_map(tile_dependencies) {
            if seen.insert(id) {
                ctx.add_dependency(id);
            }
        }
        Ok(tileset)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// The assets a tile needs before it can draw and collide.
fn tile_dependencies(tile: &TileDef3D) -> impl Iterator<Item = AssetId> + '_ {
    let collision_mesh = match tile.collision {
        TileCollision3D::Mesh(Some(mesh)) => Some(mesh),
        _ => None,
    };
    tile.parts
        .iter()
        .flat_map(|part| [part.mesh, part.material])
        .chain(collision_mesh)
}

/// Validate a baked tileset, naming the first tile and field at fault.
pub(super) fn tileset_from_stored(stored: StoredTileset3D) -> Result<Tileset3D, String> {
    if let Some(type_name) = stored.type_name.as_deref() {
        if type_name != Tileset3D::TYPE_NAME {
            return Err(format!(
                "tileset type is '{type_name}', expected '{}'",
                Tileset3D::TYPE_NAME
            ));
        }
    }
    let tiles = stored
        .tiles
        .into_iter()
        .map(tile_from_stored)
        .collect::<Result<Vec<_>, _>>()?;
    Tileset3D::new(tiles).map_err(|id| format!("tile id {id} is used by more than one tile"))
}

fn tile_from_stored(stored: StoredTileDef3D) -> Result<TileDef3D, String> {
    let id = stored.id;
    if stored.parts.is_empty() {
        return Err(format!("tile {id} has no parts"));
    }
    let parts = stored
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            part_from_stored(part).map_err(|error| format!("tile {id} part {index} {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let collision = collision_from_stored(&stored).map_err(|error| format!("tile {id} {error}"))?;
    Ok(TileDef3D {
        id,
        name: stored.name,
        preview: stored.preview.unwrap_or(AssetId::NIL),
        parts,
        collision,
        navigation: stored.navigation,
        navigation_area: stored.navigation_area,
        cast_shadows: stored.cast_shadows,
        properties: stored.properties,
    })
}

fn part_from_stored(part: &StoredTilePart3D) -> Result<TilePart3D, String> {
    if part.mesh == AssetId::NIL {
        return Err("has no mesh".to_string());
    }
    if part.material == AssetId::NIL {
        return Err("has no material".to_string());
    }
    let rotation = Quat::from_array(part.rotation);
    let length = rotation.length();
    if !length.is_finite() || length <= f32::EPSILON {
        return Err(format!(
            "rotation {:?} is not a usable quaternion",
            part.rotation
        ));
    }
    let transform = Affine3A::from_scale_rotation_translation(
        Vec3::from_array(part.scale),
        rotation / length,
        Vec3::from_array(part.translation),
    );
    if !transform.is_finite() {
        return Err("transform is not finite".to_string());
    }
    Ok(TilePart3D {
        mesh: part.mesh,
        material: part.material,
        transform,
    })
}

fn collision_from_stored(tile: &StoredTileDef3D) -> Result<TileCollision3D, String> {
    match tile.collision {
        StoredTileCollisionKind3D::None => {
            if tile.collision_box.is_some() || tile.collision_mesh.is_some() {
                return Err("has no collision but sets `box` or `collision_mesh`".to_string());
            }
            Ok(TileCollision3D::None)
        }
        StoredTileCollisionKind3D::Box => {
            if tile.collision_mesh.is_some() {
                return Err("has box collision but sets `collision_mesh`".to_string());
            }
            tile.collision_box
                .map(box_from_stored)
                .transpose()
                .map(TileCollision3D::Box)
        }
        StoredTileCollisionKind3D::Mesh => {
            if tile.collision_box.is_some() {
                return Err("has mesh collision but sets `box`".to_string());
            }
            if tile.collision_mesh == Some(AssetId::NIL) {
                return Err("collision_mesh names no mesh".to_string());
            }
            Ok(TileCollision3D::Mesh(tile.collision_mesh))
        }
    }
}

fn box_from_stored(stored: StoredTileBox3D) -> Result<TileBox3D, String> {
    let center = Vec3::from_array(stored.center);
    let size = Vec3::from_array(stored.size);
    if !center.is_finite() || !size.is_finite() || size.min_element() <= 0.0 {
        return Err(format!(
            "box center {center} size {size} must be finite with a positive size"
        ));
    }
    Ok(TileBox3D { center, size })
}
