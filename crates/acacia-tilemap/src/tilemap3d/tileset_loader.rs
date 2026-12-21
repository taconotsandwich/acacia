//! Loader turning a baked [`StoredTileset3D`] into a validated [`Tileset3D`].
//!
//! Every part mesh, part material and collision mesh becomes a load
//! dependency, so a tileset is ready only once everything it draws is. The
//! preview image is editor-only and stays out of the runtime graph.

use std::collections::HashSet;
use std::fmt;

use acacia_core::{Asset, AssetId};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{Affine3A, Quat, Vec3};

use super::tileset::{
    StoredTileBox3D, StoredTileCollisionKind3D, StoredTileDef3D, StoredTilePart3D, StoredTileset3D, TileBox3D,
    TileCollision3D, TileDef3D, TilePart3D, Tileset3D,
};

/// Error returned when validating or encoding a [`StoredTileset3D`].
#[derive(Debug)]
pub enum Tileset3DError {
    WrongType {
        actual: String,
        expected: &'static str,
    },
    DuplicateTileId(u32),
    EmptyParts {
        tile_id: u32,
    },
    MissingMesh {
        tile_id: u32,
        part_index: usize,
    },
    MissingMaterial {
        tile_id: u32,
        part_index: usize,
    },
    InvalidRotation {
        tile_id: u32,
        part_index: usize,
        rotation: [f32; 4],
    },
    NonFiniteTransform {
        tile_id: u32,
        part_index: usize,
    },
    UnexpectedCollisionGeometry {
        tile_id: u32,
    },
    UnexpectedCollisionMesh {
        tile_id: u32,
    },
    UnexpectedCollisionBox {
        tile_id: u32,
    },
    MissingCollisionMesh {
        tile_id: u32,
    },
    InvalidCollisionBox {
        tile_id: u32,
        center: Vec3,
        size: Vec3,
    },
    #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring"))]
    EncodeToml(toml::ser::Error),
}

impl fmt::Display for Tileset3DError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongType { actual, expected } => {
                write!(f, "tileset type is '{actual}', expected '{expected}'")
            }
            Self::DuplicateTileId(id) => write!(f, "tile id {id} is used by more than one tile"),
            Self::EmptyParts { tile_id } => write!(f, "tile {tile_id} has no parts"),
            Self::MissingMesh { tile_id, part_index } => {
                write!(f, "tile {tile_id} part {part_index} has no mesh")
            }
            Self::MissingMaterial { tile_id, part_index } => {
                write!(f, "tile {tile_id} part {part_index} has no material")
            }
            Self::InvalidRotation {
                tile_id,
                part_index,
                rotation,
            } => {
                write!(
                    f,
                    "tile {tile_id} part {part_index} rotation {rotation:?} is not a usable quaternion"
                )
            }
            Self::NonFiniteTransform { tile_id, part_index } => {
                write!(f, "tile {tile_id} part {part_index} transform is not finite")
            }
            Self::UnexpectedCollisionGeometry { tile_id } => {
                write!(f, "tile {tile_id} has no collision but sets `box` or `collision_mesh`")
            }
            Self::UnexpectedCollisionMesh { tile_id } => {
                write!(f, "tile {tile_id} has box collision but sets `collision_mesh`")
            }
            Self::UnexpectedCollisionBox { tile_id } => {
                write!(f, "tile {tile_id} has mesh collision but sets `box`")
            }
            Self::MissingCollisionMesh { tile_id } => {
                write!(f, "tile {tile_id} collision_mesh names no mesh")
            }
            Self::InvalidCollisionBox { tile_id, center, size } => {
                write!(
                    f,
                    "tile {tile_id} box center {center} size {size} must be finite with a positive size"
                )
            }
            #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring"))]
            Self::EncodeToml(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Tileset3DError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            #[cfg(any(feature = "authoring", feature = "tilemap3d-authoring"))]
            Self::EncodeToml(error) => Some(error),
            _ => None,
        }
    }
}

/// Loads baked `.acaciadata` tileset records into [`Tileset3D`].
pub struct Tileset3DLoader;

impl AssetLoader for Tileset3DLoader {
    type Asset = Tileset3D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Tileset3D, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredTileset3D =
            acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let tileset = tileset_from_stored(stored).map_err(|error| AssetError::Deserialize(error.to_string()))?;

        let mut seen = HashSet::new();
        for id in tileset.all_tiles().iter().flat_map(tile_dependencies) {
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
pub(super) fn tileset_from_stored(stored: StoredTileset3D) -> Result<Tileset3D, Tileset3DError> {
    if let Some(type_name) = stored.type_name.as_deref()
        && type_name != Tileset3D::TYPE_NAME
    {
        return Err(Tileset3DError::WrongType {
            actual: type_name.to_string(),
            expected: Tileset3D::TYPE_NAME,
        });
    }
    let tiles = stored
        .tiles
        .into_iter()
        .map(tile_from_stored)
        .collect::<Result<Vec<_>, _>>()?;
    Tileset3D::new(tiles).map_err(Tileset3DError::DuplicateTileId)
}

fn tile_from_stored(stored: StoredTileDef3D) -> Result<TileDef3D, Tileset3DError> {
    let id = stored.id;
    if stored.parts.is_empty() {
        return Err(Tileset3DError::EmptyParts { tile_id: id });
    }
    let parts = stored
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| part_from_stored(id, index, part))
        .collect::<Result<Vec<_>, _>>()?;
    let collision = collision_from_stored(&stored)?;
    Ok(TileDef3D {
        id,
        name: stored.name,
        preview: stored.preview.unwrap_or(AssetId::NIL),
        parts,
        collision,
        navigation: stored.navigation,
        navigation_area: stored.navigation_area,
        casts_shadows: stored.casts_shadows,
        properties: stored.properties,
    })
}

fn part_from_stored(tile_id: u32, part_index: usize, part: &StoredTilePart3D) -> Result<TilePart3D, Tileset3DError> {
    if part.mesh == AssetId::NIL {
        return Err(Tileset3DError::MissingMesh { tile_id, part_index });
    }
    if part.material == AssetId::NIL {
        return Err(Tileset3DError::MissingMaterial { tile_id, part_index });
    }
    let rotation = Quat::from_array(part.rotation);
    let length = rotation.length();
    if !length.is_finite() || length <= f32::EPSILON {
        return Err(Tileset3DError::InvalidRotation {
            tile_id,
            part_index,
            rotation: part.rotation,
        });
    }
    let transform = Affine3A::from_scale_rotation_translation(
        Vec3::from_array(part.scale),
        rotation / length,
        Vec3::from_array(part.translation),
    );
    if !transform.is_finite() {
        return Err(Tileset3DError::NonFiniteTransform { tile_id, part_index });
    }
    Ok(TilePart3D {
        mesh: part.mesh,
        material: part.material,
        transform,
    })
}

fn collision_from_stored(tile: &StoredTileDef3D) -> Result<TileCollision3D, Tileset3DError> {
    let tile_id = tile.id;
    match tile.collision {
        StoredTileCollisionKind3D::None => {
            if tile.collision_box.is_some() || tile.collision_mesh.is_some() {
                return Err(Tileset3DError::UnexpectedCollisionGeometry { tile_id });
            }
            Ok(TileCollision3D::None)
        }
        StoredTileCollisionKind3D::Box => {
            if tile.collision_mesh.is_some() {
                return Err(Tileset3DError::UnexpectedCollisionMesh { tile_id });
            }
            tile.collision_box
                .map(|stored| box_from_stored(tile_id, stored))
                .transpose()
                .map(TileCollision3D::Box)
        }
        StoredTileCollisionKind3D::Mesh => {
            if tile.collision_box.is_some() {
                return Err(Tileset3DError::UnexpectedCollisionBox { tile_id });
            }
            if tile.collision_mesh == Some(AssetId::NIL) {
                return Err(Tileset3DError::MissingCollisionMesh { tile_id });
            }
            Ok(TileCollision3D::Mesh(tile.collision_mesh))
        }
    }
}

fn box_from_stored(tile_id: u32, stored: StoredTileBox3D) -> Result<TileBox3D, Tileset3DError> {
    let center = Vec3::from_array(stored.center);
    let size = Vec3::from_array(stored.size);
    if !center.is_finite() || !size.is_finite() || size.min_element() <= 0.0 {
        return Err(Tileset3DError::InvalidCollisionBox { tile_id, center, size });
    }
    Ok(TileBox3D { center, size })
}
