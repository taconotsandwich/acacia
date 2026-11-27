use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_loader::Handle;
use acacia_physics2d::{BodyType2D, Collider2D, Rigidbody2D};
use acacia_render2d::{Rect2, TextureAtlas};
use glam::{IVec2, UVec2, Vec2};

use super::{TilemapColliderChild, TilemapColliderState};
use crate::{
    TileCell,
    rect_int::RectInt,
    tilemap::Tilemap2D,
    tileset::{TileCollision, TileDef, Tileset},
};

pub(super) fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapColliderState>("TilemapColliderState");
    world.register_component::<TilemapColliderChild>("TilemapColliderChild");
    world
}

pub(super) fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef>) -> (Handle<Tileset>, AssetId) {
    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    atlas_handle.set_loading();
    atlas_handle.set_loaded(TextureAtlas {
        width: 64,
        height: 64,
        ..Default::default()
    });

    let id = AssetId::new();
    let handle = Handle::<Tileset>::new(id);
    handle.set_loading();
    handle.set_loaded(Tileset {
        atlas: atlas_handle,
        tile_size,
        tiles: defs,
    });
    (handle, id)
}

pub(super) fn def_full() -> TileDef {
    TileDef {
        sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision::Full),
        navigation: None,
        properties: Default::default(),
        animation: Vec::new(),
    }
}

pub(super) fn def_shape(points: Vec<Vec2>) -> TileDef {
    TileDef {
        sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision::Shape(points)),
        navigation: None,
        properties: Default::default(),
        animation: Vec::new(),
    }
}

pub(super) fn def_no_collision() -> TileDef {
    TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)))
}

pub(super) fn make_static_body() -> Rigidbody2D {
    Rigidbody2D {
        body_type: BodyType2D::Static,
        ..Default::default()
    }
}

pub(super) fn spawn_tilemap(
    world: &mut World,
    tiles: Vec<TileCell>,
    size: UVec2,
    tileset: Handle<Tileset>,
) -> Entity {
    spawn_tilemap_in(world, tilemap_at_origin(size, tiles, tileset))
}

/// Tilemap over `size` cells from cell `(0, 0)`.
pub(super) fn tilemap_at_origin(
    size: UVec2,
    tiles: Vec<TileCell>,
    tileset: Handle<Tileset>,
) -> Tilemap2D {
    tilemap_in(RectInt::new(IVec2::ZERO, size.as_ivec2()), tiles, tileset)
}

pub(super) fn tilemap_in(
    bounds: RectInt,
    tiles: Vec<TileCell>,
    tileset: Handle<Tileset>,
) -> Tilemap2D {
    Tilemap2D::with_tiles(tileset, Handle::new(AssetId::new()), bounds, 0, 0, tiles)
        .expect("one cell per bounds cell")
}

pub(super) fn spawn_tilemap_in(world: &mut World, tilemap: Tilemap2D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    entity
}

pub(super) fn collider_children(world: &World, parent: Entity) -> Vec<Entity> {
    world
        .collect_descendants(parent)
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapColliderChild>(*child)
                .is_some()
        })
        .collect()
}
