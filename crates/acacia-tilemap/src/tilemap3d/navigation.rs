//! Tilemap3D navigation: the triangles of every chunk as navmesh bake
//! surfaces, one per chunk and navigation area, in world space.

use std::collections::BTreeSet;

use acacia_core::Entity;
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_ecs::world::World;
use acacia_ecs::{Active, With};
use acacia_loader::AssetServer;
use acacia_navigation_core::bake::{BakeSurface, NavMeshBuilder3D};
use glam::Affine3A;

use super::collision::merge::{build_chunk, ChunkMesh};
use super::meshes::loaded_tileset;
use super::tilemap::Tilemap3D;
use super::tileset::{TileCollision3D, TileDef3D, TileNavigationSource};

/// What a tile with `navigation = "mesh"` bakes: its render meshes, the way
/// collision takes them for `TileCollision3D::Mesh(None)`.
static RENDER_MESHES: TileCollision3D = TileCollision3D::Mesh(None);

/// Add the navigation surfaces of every active [`Tilemap3D`] in `world` to
/// `builder`: one [`BakeSurface`] per chunk and navigation area, in world
/// space.
///
/// A tile's `navigation` picks what it bakes: its collision shape (full boxes
/// side by side drop the faces they share), its render meshes, or nothing.
/// Its `navigation_area` becomes the surface's area override. A tilemap whose
/// tileset is still loading, or a chunk with a tile mesh still loading, is
/// left out with a warning; a mesh that failed to load adds nothing.
pub fn add_tilemap3d_navigation_surfaces(builder: &mut NavMeshBuilder3D, world: &World) {
    let mut tilemaps = Vec::new();
    world.query_each::<Entity, Active, With<Tilemap3D>>(|entity| tilemaps.push(entity));
    let server = world.get_resource::<AssetServer>();
    for entity in tilemaps {
        let Some(tilemap) = world.get_component::<Tilemap3D>(entity) else {
            continue;
        };
        let transform = world
            .get_component::<GlobalTransform3D>(entity)
            .map(|transform| *transform)
            .unwrap_or_default();
        add_tilemap(builder, server.as_deref(), entity, &tilemap, transform);
    }
}

fn add_tilemap(
    builder: &mut NavMeshBuilder3D,
    server: Option<&AssetServer>,
    entity: Entity,
    tilemap: &Tilemap3D,
    transform: GlobalTransform3D,
) {
    let cells = tilemap.cells();
    let keys = cells.chunk_keys();
    if keys.is_empty() {
        return;
    }
    let Some(tileset) = loaded_tileset(server, tilemap.tileset()) else {
        tracing::warn!("Tilemap3D {entity:?} has no loaded tileset; not baked");
        return;
    };
    // The chunk build bakes the scale into tilemap-local vertices; rotation
    // and position then place them in the world.
    let placement = Affine3A::from_rotation_translation(transform.rotation, transform.position);
    for key in keys {
        let chunk = cells.chunk(key).expect("listed chunk keys exist");
        let areas: BTreeSet<Option<u8>> = chunk
            .cells()
            .iter()
            .filter_map(|(_, value)| value.tile_id().and_then(|id| tileset.tile(id)))
            .filter(|tile| tile.navigation != TileNavigationSource::None)
            .map(|tile| tile.navigation_area)
            .collect();
        let built: Result<Vec<_>, _> = areas
            .into_iter()
            .map(|area| {
                build_chunk(
                    tilemap,
                    &tileset,
                    server,
                    transform.scale,
                    key,
                    chunk,
                    |tile| navigation_shape(tile, area),
                )
                .map(|mesh| (area, mesh))
            })
            .collect();
        let Ok(built) = built else {
            tracing::warn!("Tilemap3D {entity:?}: chunk {key} waits on a tile mesh; not baked");
            continue;
        };
        for (area, mesh) in built {
            if !mesh.is_empty() {
                builder.add_surface(surface(mesh, placement, area));
            }
        }
    }
}

/// What `tile` bakes into the surface of area `area`: `None` when it bakes
/// into another area or nothing at all.
fn navigation_shape(tile: &TileDef3D, area: Option<u8>) -> Option<&TileCollision3D> {
    if tile.navigation_area != area {
        return None;
    }
    match tile.navigation {
        TileNavigationSource::None => None,
        TileNavigationSource::Collision => Some(&tile.collision),
        TileNavigationSource::Mesh => Some(&RENDER_MESHES),
    }
}

/// One chunk area's triangles as a world-space bake surface.
fn surface(mesh: ChunkMesh, placement: Affine3A, area: Option<u8>) -> BakeSurface {
    BakeSurface {
        vertices: mesh
            .vertices
            .into_iter()
            .map(|vertex| placement.transform_point3(vertex))
            .collect(),
        indices: mesh.indices.into_iter().flatten().collect(),
        area_override: area,
    }
}
