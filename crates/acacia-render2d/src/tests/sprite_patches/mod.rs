use acacia_core::engine::ToScript;
use acacia_core::{Asset, AssetId, Rect, Vector2};
use acacia_loader::Handle;
use glam::{Vec2, Vec4};

use crate::render_feature::compose_affine;
use crate::sprite_asset::{Sprite, TextureAtlas};

use super::*;

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let h = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, value);
    h
}

fn make_atlas_and_sprite(rect: Rect, ppu: f32, border: Option<Vec4>) -> (TextureAtlas, Sprite) {
    let atlas = TextureAtlas {
        width: 16,
        height: 16,
        ..Default::default()
    };
    let atlas_handle = loaded(atlas.clone());
    let mut sprite = crate::engine::sprite_from_atlas(atlas_handle, rect, Vec2::splat(0.5), ppu);
    sprite.border = border.to_script();
    (atlas, sprite)
}

#[test]
fn sliced_zero_size_emits_no_patches() {
    let (atlas, sprite) = make_atlas_and_sprite(
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        1.0,
        Some(Vec4::new(2.0, 2.0, 2.0, 2.0)),
    );
    let mut out = Vec::new();
    assert!(!build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(0.0, 4.0),
        false,
        false,
        &mut out
    ));
    assert!(out.is_empty());
    assert!(!build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(4.0, 0.0),
        false,
        false,
        &mut out
    ));
    assert!(out.is_empty());
}

#[test]
fn sliced_without_border_emits_single_stretched_quad() {
    let (atlas, sprite) =
        make_atlas_and_sprite(Rect::from_min_max(Vector2::splat(4.0), Vector2::splat(12.0)), 4.0, None);
    let mut out = Vec::new();
    assert!(!build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(10.0, 6.0),
        false,
        false,
        &mut out
    ));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].local_min, Vec2::ZERO);
    assert_eq!(out[0].local_max, Vec2::new(10.0, 6.0));
    assert_eq!(out[0].uv_min, Vec2::splat(0.25));
    assert_eq!(out[0].uv_max, Vec2::splat(0.75));
}

#[test]
fn sliced_nine_patch_preserves_border_thickness_and_atlas_top_bottom_uvs() {
    // 8x8 sprite at [0..8]x[0..8] in 16x16 atlas, ppu=2 -> 4x4 natural world size.
    // border = (left=2, bottom=1, right=3, top=2) px -> world (1.0, 0.5, 1.5, 1.0).
    let (atlas, sprite) = make_atlas_and_sprite(
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        2.0,
        Some(Vec4::new(2.0, 1.0, 3.0, 2.0)),
    );
    let mut out = Vec::new();
    build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(10.0, 8.0),
        false,
        false,
        &mut out,
    );
    assert_eq!(out.len(), 9);
    // Row 0 (world bottom): y in [0.0, 0.5], atlas V in [7/16, 8/16] (bottom 1 px of 8px rect).
    assert_eq!(out[0].local_min, Vec2::new(0.0, 0.0));
    assert_eq!(out[0].local_max, Vec2::new(1.0, 0.5));
    assert_eq!(out[0].uv_min, Vec2::new(0.0, 7.0 / 16.0));
    assert_eq!(out[0].uv_max, Vec2::new(2.0 / 16.0, 8.0 / 16.0));
    // Center patch (index 4): x in [1.0, 8.5], y in [0.5, 7.0], UV u in [2/16, 5/16], v in [2/16, 7/16].
    assert_eq!(out[4].local_min, Vec2::new(1.0, 0.5));
    assert_eq!(out[4].local_max, Vec2::new(8.5, 7.0));
    assert_eq!(out[4].uv_min, Vec2::new(2.0 / 16.0, 2.0 / 16.0));
    assert_eq!(out[4].uv_max, Vec2::new(5.0 / 16.0, 7.0 / 16.0));
    // Top-right corner (index 8): x in [8.5, 10.0], y in [7.0, 8.0], atlas V in [0/16, 2/16] (top 2 px).
    assert_eq!(out[8].local_min, Vec2::new(8.5, 7.0));
    assert_eq!(out[8].local_max, Vec2::new(10.0, 8.0));
    assert_eq!(out[8].uv_min, Vec2::new(5.0 / 16.0, 0.0));
    assert_eq!(out[8].uv_max, Vec2::new(8.0 / 16.0, 2.0 / 16.0));
}

#[test]
fn sliced_scales_borders_proportionally_when_target_is_smaller_than_borders() {
    // left=2, bottom=1, right=6, top=3 at ppu=1 -> bl+br=8, bb+bt=4.
    let (atlas, sprite) = make_atlas_and_sprite(
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
        1.0,
        Some(Vec4::new(2.0, 1.0, 6.0, 3.0)),
    );
    let mut out = Vec::new();
    build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(4.0, 2.0),
        false,
        false,
        &mut out,
    );
    // Center spans collapse to 0; only the 4 corners remain, scaled by 0.5.
    assert_eq!(out.len(), 4);
    assert_eq!(out[0].local_min, Vec2::new(0.0, 0.0));
    assert_eq!(out[0].local_max, Vec2::new(1.0, 0.5));
    assert_eq!(out[1].local_min, Vec2::new(1.0, 0.0));
    assert_eq!(out[1].local_max, Vec2::new(4.0, 0.5));
    assert_eq!(out[2].local_min, Vec2::new(0.0, 0.5));
    assert_eq!(out[2].local_max, Vec2::new(1.0, 2.0));
    assert_eq!(out[3].local_min, Vec2::new(1.0, 0.5));
    assert_eq!(out[3].local_max, Vec2::new(4.0, 2.0));
}

#[test]
fn sliced_flip_mirrors_border_positions_across_target_size() {
    let (atlas, sprite) = make_atlas_and_sprite(
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        1.0,
        Some(Vec4::new(1.0, 2.0, 3.0, 1.0)),
    );
    let mut out = Vec::new();
    build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Sliced,
        Vec2::new(10.0, 10.0),
        true,
        true,
        &mut out,
    );
    assert_eq!(out.len(), 9);
    // Unflipped bottom-left (x=[0,1], y=[0,2]) mirrors to top-right (x=[9,10], y=[8,10]).
    assert_eq!(out[0].local_min, Vec2::new(9.0, 8.0));
    assert_eq!(out[0].local_max, Vec2::new(10.0, 10.0));
    // Unflipped top-right (x=[7,10], y=[9,10]) mirrors to bottom-left (x=[0,3], y=[0,1]).
    assert_eq!(out[8].local_min, Vec2::new(0.0, 0.0));
    assert_eq!(out[8].local_max, Vec2::new(3.0, 1.0));
}

#[test]
fn tiled_crops_partial_edge_uvs_inside_sprite_rect() {
    // 4x4 sprite at [4..8]x[4..8] in 16x16 atlas, ppu=2 -> 2x2 tile size, no border.
    // Target size = (5.0, 3.0) -> 2.5 tiles wide (2 full + 0.5 partial) x
    // 1.5 tiles tall (1 full + 0.5 partial) = 6 quads.
    let (atlas, sprite) =
        make_atlas_and_sprite(Rect::from_min_max(Vector2::splat(4.0), Vector2::splat(8.0)), 2.0, None);
    let mut out = Vec::new();
    let clamped = build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Tiled,
        Vec2::new(5.0, 3.0),
        false,
        false,
        &mut out,
    );
    assert!(!clamped);
    assert_eq!(out.len(), 6);
    // Partial right tile on bottom row (index 2): x=[4,5], y=[0,2], u=[0.25, 0.375], v=[0.25, 0.5].
    assert_eq!(out[2].local_min, Vec2::new(4.0, 0.0));
    assert_eq!(out[2].local_max, Vec2::new(5.0, 2.0));
    assert_eq!(out[2].uv_min, Vec2::new(0.25, 0.25));
    assert_eq!(out[2].uv_max, Vec2::new(0.375, 0.5));
    // Partial top-right tile (index 5): x=[4,5], y=[2,3], u=[0.25, 0.375], v=[0.375, 0.5] (bottom half of tile).
    assert_eq!(out[5].local_min, Vec2::new(4.0, 2.0));
    assert_eq!(out[5].local_max, Vec2::new(5.0, 3.0));
    assert_eq!(out[5].uv_min, Vec2::new(0.25, 0.375));
    assert_eq!(out[5].uv_max, Vec2::new(0.375, 0.5));
    for patch in &out {
        assert!(patch.uv_min.x >= 0.25 && patch.uv_max.x <= 0.5);
        assert!(patch.uv_min.y >= 0.25 && patch.uv_max.y <= 0.5);
    }
}

#[test]
fn tiled_with_border_fixes_corners_and_tiles_edges_and_center() {
    // 8x8 sprite at [0..8]x[0..8], ppu=1, border=(1,1,1,1) -> center tile is 6x6.
    // target = (14, 8) -> dl=1, d_mid_x=12 (2 tiles), dr=1 -> 4 columns;
    // db=1, d_mid_y=6 (1 tile), dt=1 -> 3 rows = 12 quads.
    let (atlas, sprite) = make_atlas_and_sprite(
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        1.0,
        Some(Vec4::ONE),
    );
    let mut out = Vec::new();
    let clamped = build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Tiled,
        Vec2::new(14.0, 8.0),
        false,
        false,
        &mut out,
    );
    assert!(!clamped);
    assert_eq!(out.len(), 12);
}

#[test]
fn tiled_enforces_max_quad_cap_deterministically() {
    let (atlas, sprite) = make_atlas_and_sprite(Rect::from_min_max(Vector2::ZERO, Vector2::ONE), 100.0, None);
    let mut out = Vec::new();
    let clamped = build_sprite_patches(
        &sprite,
        &atlas,
        SpriteDrawMode::Tiled,
        Vec2::new(1_000_000.0, 1_000_000.0),
        false,
        false,
        &mut out,
    );
    assert!(clamped);
    assert!(out.len() <= MAX_TILED_SPRITE_QUADS);
    assert_eq!(out.len(), MAX_TILED_SPRITE_QUADS);
}

#[test]
fn compose_patch_affine_matches_full_affine_under_rotation_scale_and_pivot() {
    let pos = Vec2::new(3.0, -4.0);
    let rot = 0.7_f32;
    let scale = Vec2::new(2.0, 1.5);
    let size = Vec2::new(10.0, 6.0);
    let pivot = Vec2::new(0.25, 0.75);
    let (full_r0, full_r1) = compose_affine(pos, rot, scale, size);
    let (patch_r0, patch_r1) =
        compose_patch_affine(pos, rot, scale, size, pivot, Vec2::new(2.0, 1.0), Vec2::new(7.0, 4.0));

    let eval = |r0: [f32; 3], r1: [f32; 3], corner: Vec2, p: Vec2| -> Vec2 {
        let local = corner - p;
        Vec2::new(
            r0[0] * local.x + r0[1] * local.y + r0[2],
            r1[0] * local.x + r1[1] * local.y + r1[2],
        )
    };
    for (patch_corner, full_corner) in [
        (Vec2::ZERO, Vec2::new(2.0 / 10.0, 1.0 / 6.0)),
        (Vec2::X, Vec2::new(7.0 / 10.0, 1.0 / 6.0)),
        (Vec2::Y, Vec2::new(2.0 / 10.0, 4.0 / 6.0)),
        (Vec2::ONE, Vec2::new(7.0 / 10.0, 4.0 / 6.0)),
    ] {
        let a = eval(patch_r0, patch_r1, patch_corner, Vec2::ZERO);
        let b = eval(full_r0, full_r1, full_corner, pivot);
        assert!((a - b).length() < 1e-4, "mismatch: patch={a:?} vs full={b:?}");
    }
}
