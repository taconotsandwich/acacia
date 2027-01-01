use acacia_core::{AssetId, Rect, Vector2};
use acacia_loader::Handle;
use glam::Vec2;

use crate::render_feature::compose_affine;
use crate::sprite_asset::{Sprite, SpriteMesh, TextureAtlas};

use super::*;

fn base_sprite_with_mesh(mesh: Option<SpriteMesh>) -> Sprite {
    let mut s = crate::engine::sprite_from_atlas(
        Handle::<TextureAtlas>::new(AssetId::new()),
        Rect::from_min_max(Vector2::new(10.0, 20.0), Vector2::new(20.0, 40.0)),
        Vec2::splat(0.5),
        10.0,
    );
    s.mesh = mesh;
    s
}

#[test]
fn valid_sprite_mesh_rejects_empty_mismatched_oob_and_non_finite_meshes() {
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(None)).is_none());

    let empty = SpriteMesh {
        vertices: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(empty))).is_none());

    let mismatched = SpriteMesh {
        vertices: vec![Vec2::new(10.0, 20.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 40.0)],
        uvs: vec![Vec2::ZERO, Vec2::X],
        indices: vec![0, 1, 2],
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(mismatched))).is_none());

    let bad_index_count = SpriteMesh {
        vertices: vec![Vec2::new(10.0, 20.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 40.0)],
        uvs: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
        indices: vec![0, 1],
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(bad_index_count))).is_none());

    let oob = SpriteMesh {
        vertices: vec![Vec2::new(10.0, 20.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 40.0)],
        uvs: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
        indices: vec![0, 1, 3],
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(oob))).is_none());

    let non_finite = SpriteMesh {
        vertices: vec![Vec2::new(f32::NAN, 20.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 40.0)],
        uvs: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
        indices: vec![0, 1, 2],
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(non_finite))).is_none());

    let valid = SpriteMesh {
        vertices: vec![Vec2::new(10.0, 20.0), Vec2::new(20.0, 20.0), Vec2::new(10.0, 40.0)],
        uvs: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
        indices: vec![0, 1, 2],
    };
    assert!(valid_sprite_mesh(&base_sprite_with_mesh(Some(valid))).is_some());
}

#[test]
fn build_polygon_vertices_maps_top_down_pixels_to_world_y_up_quad_space() {
    let rect = Rect::from_min_max(Vector2::new(10.0, 20.0), Vector2::new(20.0, 40.0));
    let mesh = SpriteMesh {
        vertices: vec![
            Vec2::new(10.0, 20.0), // top-left pixel
            Vec2::new(20.0, 20.0), // top-right pixel
            Vec2::new(10.0, 40.0), // bottom-left pixel
            Vec2::new(15.0, 30.0), // center pixel
        ],
        uvs: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(0.5, 0.5),
        ],
        indices: vec![0, 1, 2],
    };
    let verts = build_polygon_vertices(rect, &mesh);
    assert_eq!(verts[0].corner, [0.0, 1.0]);
    assert_eq!(verts[0].uv, [0.0, 1.0]);
    assert_eq!(verts[1].corner, [1.0, 1.0]);
    assert_eq!(verts[1].uv, [1.0, 1.0]);
    assert_eq!(verts[2].corner, [0.0, 0.0]);
    assert_eq!(verts[2].uv, [0.0, 0.0]);
    assert_eq!(verts[3].corner, [0.5, 0.5]);
    assert_eq!(verts[3].uv, [0.5, 0.5]);
}

#[test]
fn polygon_flip_transform_mirrors_silhouette_while_keeping_world_anchor_fixed() {
    let pos = Vec2::new(3.0, 5.0);
    let size = Vec2::new(4.0, 2.0);
    let pivot = Vec2::new(0.25, 0.75);
    let (scale_f, pivot_f) = polygon_flip_transform(Vec2::ONE, pivot, true, true);
    let (r0, r1) = compose_affine(pos, 0.0, scale_f, size);

    let eval = |corner: Vec2| -> Vec2 {
        let local = corner - pivot_f;
        Vec2::new(
            r0[0] * local.x + r0[1] * local.y + r0[2],
            r1[0] * local.x + r1[1] * local.y + r1[2],
        )
    };
    // Unflipped sprite spans x in [3 - 1, 3 + 3] = [2, 6], y in [5 - 1.5, 5 + 0.5] = [3.5, 5.5].
    // Corner (0, 0) mirrors to top-right (6, 5.5); corner (1, 1) mirrors to bottom-left (2, 3.5).
    assert_eq!(eval(Vec2::ZERO), Vec2::new(6.0, 5.5));
    assert_eq!(eval(Vec2::ONE), Vec2::new(2.0, 3.5));
}
