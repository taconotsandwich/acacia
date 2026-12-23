use super::*;
use acacia_app::App;
use acacia_core::Geometry2D;
use acacia_curve::{Spline2D, SplineData, SplinePoint2D};
use acacia_physics2d::ColliderProps2D;

use crate::terrain2d::{ShapePointStyle, TerrainPlugin2D};

fn setup(open: bool, collider: Collider2D) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugin(TerrainPlugin2D);
    app.world.register_component::<ColliderProps2D>("ColliderProps2D");
    let mut terrain = Terrain2D::default();
    let points = [Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)]
        .into_iter()
        .map(|position| SplinePoint2D {
            position,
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
    app.world.add_component(entity, collider);
    app.world.add_component(
        entity,
        ColliderProps2D {
            is_trigger: true,
            offset: Vec2::new(2.0, 3.0),
            ..ColliderProps2D::default()
        },
    );
    (app, entity)
}

#[test]
fn closed_shape_fills_its_polygon_collider() {
    let (mut app, entity) = setup(false, Collider2D::polygon(Vec::new()));
    let props = *app.world.get_component::<ColliderProps2D>(entity).unwrap();
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let Collider2D::Polygon { vertices } = &*collider else {
        panic!("polygon expected")
    };
    assert_eq!(
        vertices,
        &[Vec2::ZERO, Vec2::new(4.0, 0.0), Vec2::splat(4.0), Vec2::new(0.0, 4.0)]
    );
    assert!(!Geometry2D::is_polygon_clockwise(vertices));
    assert_eq!(*app.world.get_component::<ColliderProps2D>(entity).unwrap(), props);
}

#[test]
fn open_shape_fills_its_edge_collider() {
    let (mut app, entity) = setup(true, Collider2D::edge(Vec::new()));
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let Collider2D::Edge { points } = &*collider else {
        panic!("edge expected")
    };
    assert_eq!(points.len(), 4);
    assert_eq!(points.first(), Some(&Vec2::ZERO));
    assert_eq!(points.last(), Some(&Vec2::new(0.0, 4.0)));
}

#[test]
fn collider_offset_moves_the_outline_outward() {
    let (mut app, entity) = setup(false, Collider2D::polygon(Vec::new()));
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .collider_offset = 0.5;
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let Collider2D::Polygon { vertices } = &*collider else {
        panic!("polygon expected")
    };
    let expected = [
        Vec2::splat(-0.5),
        Vec2::new(4.5, -0.5),
        Vec2::splat(4.5),
        Vec2::new(-0.5, 4.5),
    ];
    for (&actual, expected) in vertices.iter().zip(expected) {
        assert!(actual.distance(expected) < 1e-4);
    }
}

#[test]
fn collider_offset_moves_an_open_outline_along_its_end_normals() {
    let (mut app, entity) = setup(true, Collider2D::edge(Vec::new()));
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .collider_offset = 0.5;
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let Collider2D::Edge { points } = &*collider else {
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
        assert!(actual.distance(expected) < 1e-4, "{actual} vs {expected}");
    }
}

#[test]
fn update_collider_off_leaves_the_collider_alone() {
    let original = Collider2D::edge(vec![Vec2::new(-2.0, -1.0), Vec2::new(2.0, -1.0)]);
    let (mut app, entity) = setup(true, original.clone());
    app.world
        .get_component_mut::<Terrain2D>(entity)
        .unwrap()
        .update_collider = false;
    sync_terrain_2d_collider_system(&mut app.world);
    assert_eq!(*app.world.get_component::<Collider2D>(entity).unwrap(), original);
}

#[test]
fn closed_shape_repeats_the_first_edge_point() {
    let (mut app, entity) = setup(false, Collider2D::edge(Vec::new()));
    sync_terrain_2d_collider_system(&mut app.world);
    let collider = app.world.get_component::<Collider2D>(entity).unwrap();
    let Collider2D::Edge { points } = &*collider else {
        panic!("edge expected")
    };
    assert_eq!(points.len(), 5);
    assert_eq!(points.first(), points.last());
}

#[test]
fn an_incompatible_collider_is_preserved() {
    let original = Collider2D::circle(3.0);
    let (mut app, entity) = setup(false, original.clone());
    sync_terrain_2d_collider_system(&mut app.world);
    assert_eq!(*app.world.get_component::<Collider2D>(entity).unwrap(), original);
    assert!(app.world.get_component::<ShapeColliderWarning>(entity).is_some());
}
