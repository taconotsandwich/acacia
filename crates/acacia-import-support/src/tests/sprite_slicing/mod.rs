use super::*;
use crate::sprite_settings::{AutomaticSlicing, FrameEntry, GridSlicing, PolygonSlicing, SpriteSettings};
use acacia_core::Vector2;

fn settings(mode: SpriteMode) -> SpriteSettings {
    SpriteSettings {
        pixels_per_unit: 100.0,
        pivot: [0.5, 0.5],
        border: [0.0; 4],
        mode,
        grid: GridSlicing {
            cell_size: [1, 1],
            padding: 0,
            offset: [0, 0],
            name_prefix: "sprite".to_string(),
        },
        polygon: PolygonSlicing {
            sides: 8,
            outline: Vec::new(),
        },
        automatic: AutomaticSlicing {
            min_alpha: 1,
            trim: true,
        },
        frames: Vec::new(),
    }
}

fn frame(id: &str, rect: [u32; 4]) -> FrameEntry {
    FrameEntry {
        id: id.to_string(),
        name: id.to_string(),
        rect,
        pivot: [0.5, 0.5],
        border: [0.0; 4],
        outline: Vec::new(),
        physics: Vec::new(),
    }
}

#[test]
fn single_mode_emits_one_full_rect() {
    let s = settings(SpriteMode::Single);
    let out = slice_sprites(32, 24, &vec![0; 32 * 24 * 4], &s).expect("slice");
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].rect, Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, 24.0)));
}

#[test]
fn grid_mode_enumerates_cells() {
    let mut s = settings(SpriteMode::Grid);
    s.grid.cell_size = [16, 16];
    let out = slice_sprites(32, 16, &vec![0; 32 * 16 * 4], &s).expect("slice");
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].rect, Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0)));
    assert_eq!(
        out[1].rect,
        Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0))
    );
}

#[test]
fn grid_mode_with_offset_and_padding() {
    let mut s = settings(SpriteMode::Grid);
    s.grid.cell_size = [4, 4];
    s.grid.offset = [1, 1];
    s.grid.padding = 1;
    let out = slice_sprites(11, 6, &vec![0; 11 * 6 * 4], &s).expect("slice");
    assert_eq!(out.len(), 2);
    assert_eq!(
        out[0].rect,
        Rect::from_min_max(Vector2::new(1.0, 1.0), Vector2::new(5.0, 5.0))
    );
    assert_eq!(
        out[1].rect,
        Rect::from_min_max(Vector2::new(6.0, 1.0), Vector2::new(10.0, 5.0))
    );
}

#[test]
fn grid_mode_accepts_the_maximum_bounded_offset_and_padding() {
    let mut s = settings(SpriteMode::Grid);
    s.grid.offset = [16_383, 0];
    s.grid.padding = 16_384;
    let out = slice_sprites(16_384, 1, &[], &s).expect("slice at integer boundary");

    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].rect,
        Rect::from_min_max(Vector2::new(16_383.0, 0.0), Vector2::new(16_384.0, 1.0))
    );
}

#[test]
fn manual_mode_uses_frame_table() {
    let mut s = settings(SpriteMode::Manual);
    s.frames = vec![frame("a", [0, 0, 8, 8]), frame("b", [8, 0, 8, 8])];
    let out = slice_sprites(16, 8, &vec![0; 16 * 8 * 4], &s).expect("slice");
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].id_basis, "a");
    assert_eq!(out[1].id_basis, "b");
}

#[test]
fn manual_mode_accepts_a_rect_ending_at_the_image_boundary() {
    let mut s = settings(SpriteMode::Manual);
    s.frames = vec![frame("edge", [16_383, 0, 1, 1])];
    let out = slice_sprites(16_384, 1, &[], &s).expect("slice at image boundary");

    assert_eq!(
        out[0].rect,
        Rect::from_min_max(Vector2::new(16_383.0, 0.0), Vector2::new(16_384.0, 1.0))
    );
}

#[test]
fn polygon_sides_produces_triangulated_mesh() {
    let mut s = settings(SpriteMode::Polygon);
    s.polygon.sides = 6;
    let out = slice_sprites(16, 16, &vec![0; 16 * 16 * 4], &s).expect("slice");
    assert_eq!(out.len(), 1);
    let mesh = out[0].mesh.as_ref().expect("polygon mesh");
    assert_eq!(mesh.vertices.len(), 6);
    assert_eq!(mesh.indices.len(), 12);
}

#[test]
fn automatic_mode_finds_isolated_regions() {
    let w = 8u32;
    let h = 4u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..2 {
            let i = ((y * w + x) * 4) as usize;
            rgba[i + 3] = 255;
        }
    }
    for y in 0..h {
        for x in 6..8 {
            let i = ((y * w + x) * 4) as usize;
            rgba[i + 3] = 255;
        }
    }
    let s = settings(SpriteMode::Automatic);
    let out = slice_sprites(w, h, &rgba, &s).expect("slice");
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].rect, Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 4.0)));
    assert_eq!(
        out[1].rect,
        Rect::from_min_max(Vector2::new(6.0, 0.0), Vector2::new(8.0, 4.0))
    );
}
