use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Rect, RectInt, Vector2, Vector2Int};
use acacia_loader::Handle;
use acacia_render2d::TextureAtlas;
use glam::{UVec2, Vec2};

use super::TileAnimations;
use crate::frame_prep::prepare_tilemap;
use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::Tilemap2D;
use crate::tileset::{TileAnimationFrame, TileDef2D};

#[test]
fn apply_swaps_uv_and_geom_tables_when_animation_advances() {
    let mut tile0 = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    tile0.animation = vec![
        TileAnimationFrame {
            tile_id: 0,
            duration_secs: 0.25,
        },
        TileAnimationFrame {
            tile_id: 1,
            duration_secs: 0.25,
        },
    ];
    let tile1 = TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0)));
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::splat(16),
        vec![tile0, tile1],
    );
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 32,
        height: 16,
        ..Default::default()
    });
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    let mut collected = prepare_tilemap(
        acacia_core::Entity::new(1, 0),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-16.0), Vector2::splat(32.0)),
    )
    .unwrap();

    let expected_tile_1_uv = collected.tile_uvs[1];
    assert_ne!(collected.tile_uvs[0], expected_tile_1_uv);

    let mut animations = TileAnimations::default();
    animations.apply(&tileset, 0.25, &mut collected);

    assert_eq!(collected.tile_uvs[0], expected_tile_1_uv);
    assert_eq!(collected.upload_keys.tile_uvs.animation_step, 1);
    assert_eq!(collected.upload_keys.tile_geom.animation_step, 1);
}

#[test]
fn apply_rebuilds_cached_tables_when_animation_step_advances_again() {
    let mut tile0 = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    tile0.animation = vec![
        TileAnimationFrame {
            tile_id: 0,
            duration_secs: 0.25,
        },
        TileAnimationFrame {
            tile_id: 1,
            duration_secs: 0.25,
        },
    ];
    let tile1 = TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0)));
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::splat(16),
        vec![tile0, tile1],
    );
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 32,
        height: 16,
        ..Default::default()
    });
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    let base = prepare_tilemap(
        acacia_core::Entity::new(1, 0),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-16.0), Vector2::splat(32.0)),
    )
    .unwrap();

    let tile_0_uv = base.tile_uvs[0];
    let tile_1_uv = base.tile_uvs[1];
    assert_ne!(tile_0_uv, tile_1_uv);

    let mut animations = TileAnimations::default();
    let mut step1 = base.clone();
    animations.apply(&tileset, 0.25, &mut step1);
    assert_eq!(step1.tile_uvs[0], tile_1_uv);
    assert_eq!(step1.upload_keys.tile_uvs.animation_step, 1);

    let mut step2 = base.clone();
    animations.apply(&tileset, 0.50, &mut step2);
    assert_eq!(step2.upload_keys.tile_uvs.animation_step, 2);
    assert_eq!(step2.tile_uvs[0], tile_0_uv);

    let mut cached = base;
    animations.apply(&tileset, 0.50, &mut cached);
    assert!(std::sync::Arc::ptr_eq(&step2.tile_uvs, &cached.tile_uvs));
}

#[test]
fn a_tile_that_does_not_draw_stays_without_area_while_its_animation_plays() {
    let mut tile0 = TileDef2D::from_rect(Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)));
    tile0.draw = false;
    tile0.animation = vec![
        TileAnimationFrame {
            tile_id: 0,
            duration_secs: 0.25,
        },
        TileAnimationFrame {
            tile_id: 1,
            duration_secs: 0.25,
        },
    ];
    let tile1 = TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0)));
    let tileset = crate::engine::tilemap2d::new_tileset_2d(
        Handle::<TextureAtlas>::new(AssetId::new()),
        UVec2::splat(16),
        vec![tile0, tile1],
    );
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 32,
        height: 16,
        ..Default::default()
    });
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    let mut collected = prepare_tilemap(
        acacia_core::Entity::new(1, 0),
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::ZERO,
        16.0,
        Rect::from_min_max(Vector2::splat(-16.0), Vector2::splat(32.0)),
    )
    .unwrap();
    assert_eq!(collected.tile_geom[0], [0.0; 4]);

    let mut animations = TileAnimations::default();
    animations.apply(&tileset, 0.25, &mut collected);

    assert_eq!(collected.tile_geom[0], [0.0; 4]);
    assert_ne!(collected.tile_geom[1], [0.0; 4]);
}
