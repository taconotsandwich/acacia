use super::*;
use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Geometry2D, Vector2};
use acacia_spline::{Spline2D, SplineData, SplinePoint2D};

use crate::{ShapePointStyle, TerrainPlugin2D};

fn setup(open: bool, shape: ColliderShape2D) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    let mut terrain = Terrain2D::default();
    let points = [Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)]
        .into_iter()
        .map(|position| SplinePoint2D {
            position: position.to_script(),
            ..SplinePoint2D::default()
        })
        .collect();
    terrain
        .set_spline(
            Spline2D::default().with_points(points).unwrap().with_closed(!open),
            SplineData::new(vec![ShapePointStyle::default(); 4]),
        )
        .unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);
    let mut collider = Collider2D::default()
        .with_is_trigger(true)
        .with_offset(Vector2::new(2.0, 3.0))
        .unwrap();
    acacia_physics2d::engine::apply_set_collider_shape(&mut collider, shape);
    app.world.add_component(entity, collider);
    (app, entity)
}

#[test]
fn closed_shape_fills_its_polygon_collider() {
    let (mut app, entity) = setup(false, ColliderShape2D::polygon(Vec::new()));
    let before = app.world.get_component::<Collider2D>(entity).unwrap().clone();
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let ColliderShape2D::Polygon { vertices, .. } = collider.shape() else {
        panic!("polygon expected")
    };
    assert_eq!(
        vertices,
        &[Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)].to_script()
    );
    assert!(!Geometry2D::is_polygon_clockwise(vertices));
    assert_eq!(
        *collider,
        before.with_shape(collider.shape().clone()).unwrap(),
        "the sync keeps every setting but the shape"
    );
}

#[test]
fn open_shape_fills_its_edge_collider() {
    let (mut app, entity) = setup(true, ColliderShape2D::edge(Vec::new()));
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let ColliderShape2D::Edge { points, .. } = collider.shape() else {
        panic!("edge expected")
    };
    assert_eq!(points.len(), 4);
    assert_eq!(points.first(), Some(&Vector2::ZERO));
    assert_eq!(points.last(), Some(&Vector2::new(0.0, 4.0)));
}

#[test]
fn collider_offset_moves_the_outline_outward() {
    let (mut app, entity) = setup(false, ColliderShape2D::polygon(Vec::new()));
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .collider_offset = 0.5;
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let ColliderShape2D::Polygon { vertices, .. } = collider.shape() else {
        panic!("polygon expected")
    };
    let expected = [
        Vec2::splat(-0.5),
        Vec2::new(4.5, -0.5),
        Vec2::splat(4.5),
        Vec2::new(-0.5, 4.5),
    ];
    for (&actual, expected) in vertices.iter().zip(expected) {
        assert!(actual.distance(expected.to_script()) < 1e-4);
    }
}

#[test]
fn collider_offset_moves_an_open_outline_along_its_end_normals() {
    let (mut app, entity) = setup(true, ColliderShape2D::edge(Vec::new()));
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .collider_offset = 0.5;
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let ColliderShape2D::Edge { points, .. } = collider.shape() else {
        panic!("edge expected")
    };
    // An open outline faces the left of travel, the inside of this
    // square; each end moves along its own segment's normal.
    let expected = [
        Vec2::new(0.0, 0.5),
        Vec2::new(3.5, 0.5),
        Vec2::splat(3.5),
        Vec2::new(0.0, 3.5),
    ];
    assert_eq!(points.len(), expected.len());
    for (&actual, expected) in points.iter().zip(expected) {
        assert!(actual.distance(expected.to_script()) < 1e-4, "{actual} vs {expected}");
    }
}

#[test]
fn update_collider_off_leaves_the_collider_alone() {
    let original = ColliderShape2D::edge(vec![Vector2::new(-2.0, -1.0), Vector2::new(2.0, -1.0)]);
    let (mut app, entity) = setup(true, original.clone());
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .update_collider = false;
    sync_terrain_2d_collider_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<Collider2D>(entity).unwrap().shape(),
        &original
    );
}

#[test]
fn closed_shape_repeats_the_first_edge_point() {
    let (mut app, entity) = setup(false, ColliderShape2D::edge(Vec::new()));
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let ColliderShape2D::Edge { points, .. } = collider.shape() else {
        panic!("edge expected")
    };
    assert_eq!(points.len(), 5);
    assert_eq!(points.first(), points.last());
}

#[test]
fn an_incompatible_collider_is_preserved() {
    let original = ColliderShape2D::circle(3.0);
    let (mut app, entity) = setup(false, original.clone());
    sync_terrain_2d_collider_system(&mut app.world);
    assert_eq!(
        app.world.get_component::<Collider2D>(entity).unwrap().shape(),
        &original
    );
    assert!(app.world.get_component::<ShapeColliderWarning>(entity).is_some());
}
