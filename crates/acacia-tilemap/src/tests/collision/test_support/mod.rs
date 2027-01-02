use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, BodyType, Entity, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_loader::Handle;
use acacia_physics2d::{Collider2D, Rigidbody2D};
use acacia_render2d::TextureAtlas;
use glam::{UVec2, Vec2};

use super::{TilemapColliderChild, TilemapColliderState};
use crate::{
    TileCell2D, Tilemap2D,
    tile_data::TileData2D,
    tileset::{TileCollision2D, TileDef2D, Tileset2D},
};

pub(super) fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TilemapColliderState>("TilemapColliderState");
    world.register_component::<TilemapColliderChild>("TilemapColliderChild");
    world
}

pub(super) fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef2D>) -> (Handle<Tileset2D>, AssetId) {
    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 64,
            height: 64,
            ..Default::default()
        }),
    );

    let id = AssetId::new();
    let handle = Handle::<Tileset2D>::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        crate::engine::tilemap2d::new_tileset_2d(atlas_handle, tile_size, defs),
    );
    (handle, id)
}

pub(super) fn def_full() -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision2D::Full),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

pub(super) fn def_shape(points: Vec<Vec2>) -> TileDef2D {
    TileDef2D {
        sprite_rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        anchor: None,
        collision: Some(TileCollision2D::Shape(points)),
        navigation: None,
        occluder: None,
        properties: Default::default(),
        animation: Vec::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

pub(super) fn def_no_collision() -> TileDef2D {
    TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)))
}

pub(super) fn make_static_body() -> Rigidbody2D {
    Rigidbody2D::default().with_body_type(BodyType::Static)
}

pub(super) fn spawn_tilemap(
    world: &mut World,
    tiles: Vec<TileCell2D>,
    size: UVec2,
    tileset: Handle<Tileset2D>,
) -> Entity {
    spawn_tilemap_in(world, tilemap_at_origin(size, tiles, tileset))
}

/// Tilemap over `size` cells from cell `(0, 0)`.
pub(super) fn tilemap_at_origin(size: UVec2, tiles: Vec<TileCell2D>, tileset: Handle<Tileset2D>) -> Tilemap2D {
    tilemap_in(
        RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script()),
        tiles,
        tileset,
    )
}

pub(super) fn tilemap_in(bounds: RectInt, tiles: Vec<TileCell2D>, tileset: Handle<Tileset2D>) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, tiles).expect("one cell per bounds cell"))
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
        .filter(|child| world.get_component::<TilemapColliderChild>(*child).is_some())
        .collect()
}
