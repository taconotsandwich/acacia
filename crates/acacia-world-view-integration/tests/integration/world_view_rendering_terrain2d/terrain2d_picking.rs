use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Rect, Vector2};
use acacia_editor_test_support::rendering2d_fixtures::loaded_atlas_2d;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::terrain2d_picking::loaded;
use acacia_rendering_editor::viewport::test_support::terrain2d_picking::pick_at;
use acacia_rendering_editor::viewport::test_support::terrain2d_picking::spawn_terrain_node;
use acacia_spline::{Spline2D, SplineData, SplinePoint2D};
use acacia_terrain2d::ShapeAngleRange;
use acacia_terrain2d::ShapeFill;
use acacia_terrain2d::ShapePointStyle;
use acacia_terrain2d::Terrain2D;
use acacia_terrain2d::engine::Terrain2DProfileHandle;
use glam::Vec2;

/// Gives `terrain` straight sides through `positions`, each point in the default style.
fn set_linear(terrain: &mut Terrain2D, positions: &[Vec2], closed: bool) {
    let points = positions
        .iter()
        .map(|&position| SplinePoint2D {
            position: position.to_script(),
            ..SplinePoint2D::default()
        })
        .collect();
    let spline = Spline2D::default().with_points(points).unwrap().with_closed(closed);
    let styles = SplineData::new(vec![ShapePointStyle::default(); positions.len()]);
    terrain.set_spline(spline, styles).unwrap();
}

#[test]
fn clicking_inside_a_terrain2d_fill_selects_its_node() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new_without_gpu(256, 256);
    let mut terrain = Terrain2D::default();
    terrain.set_profile_handle(loaded(acacia_terrain2d::engine::new_shape_profile(
        ShapeFill {
            texture: Some(AssetId::new()),
            ..ShapeFill::default()
        },
        Vec::new(),
        Vec::new(),
    )));
    // A right triangle, whose bounds hold points its fill does not.
    set_linear(&mut terrain, &[Vec2::ZERO, Vec2::X, Vec2::Y], true);
    let transform = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::new(0.5, 0.0))
        .with_local_rotation(0.0)
        .with_local_scale(Vector2::splat(2.0))
        .to_world();
    spawn_terrain_node(&mut r, "terrain", transform, terrain);
    r.configure_editor_camera_2d();

    // Local (0.25, 0.25) and (0.75, 0.75), placed by the node transform.
    assert_eq!(pick_at(&r, Vec2::new(1.0, 0.5)).as_deref(), Some("terrain"));
    assert_eq!(pick_at(&r, Vec2::new(2.0, 1.5)), None);
}

#[test]
fn clicking_an_open_terrain2d_edge_selects_it() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new_without_gpu(256, 256);
    // A 100 x 50 texel edge sprite at 100 texels per unit draws a band
    // 0.5 units tall, centred on the line.
    let edge = acacia_render2d::engine::sprite_from_atlas(
        loaded_atlas_2d(),
        Rect::from_min_max(Vector2::ZERO, Vector2::new(100.0, 50.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let mut terrain = Terrain2D::default();
    terrain.set_profile_handle(loaded(acacia_terrain2d::engine::new_shape_profile(
        ShapeFill::default(),
        vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 0,
            sprites: vec![loaded(edge)],
        }],
        Vec::new(),
    )));
    set_linear(&mut terrain, &[Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0)], false);
    let transform = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::ZERO)
        .with_local_rotation(0.0)
        .with_local_scale(Vector2::ONE)
        .to_world();
    spawn_terrain_node(&mut r, "ground", transform, terrain);
    r.configure_editor_camera_2d();

    assert_eq!(pick_at(&r, Vec2::new(0.0, 0.1)).as_deref(), Some("ground"));
    assert_eq!(pick_at(&r, Vec2::new(0.0, 0.5)), None);
}
