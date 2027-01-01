//! 2D shape terrain colliders in a live rapier world.

use acacia_app::{App, ControlledClock};
use acacia_core::engine::ToScript;
use acacia_core::{BodyType, Entity, PhysicsEventPhase, Vector2};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_node::NodePlugin;
use acacia_physics2d::{Collider2D, ColliderShape2D, CollisionEvent2D, Rigidbody2D};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use acacia_terrain2d::{ShapePointStyle, Terrain2D, TerrainPlugin2D};
use glam::Vec2;

/// Gives `terrain` an open spline through `points`, each in the default style.
fn set_open_line(terrain: &mut Terrain2D, points: Vec<SplinePoint2D>) {
    let styles = SplineData::new(vec![ShapePointStyle::default(); points.len()]);
    let spline = Spline2D::default().with_points(points).expect("finite points");
    terrain.set_spline(spline, styles).expect("one style per point");
}

fn insert_transform(world: &mut World, entity: Entity, position: Vec2) {
    world.add_component(
        entity,
        Transform2D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE),
    );
    world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );
}

#[test]
fn ball_rests_on_a_curved_terrain2d() {
    check_curved_ground(false);
}

#[test]
fn editing_child_terrain2d_updates_its_parent_body_collider() {
    check_curved_ground(true);
}

fn check_curved_ground(child: bool) {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.add_plugin(TerrainPlugin2D);
    let clock = ControlledClock {
        frame_delta: 1.0 / 60.0,
        fixed_delta: Some(1.0 / 60.0),
    };
    clock.install(&mut app).expect("valid fixed simulation clock");

    let mut terrain = Terrain2D::default();
    terrain.set_collider_detail(32).unwrap();
    let curved_points = vec![
        SplinePoint2D {
            position: Vector2::new(-4.0, 3.0),
            in_tangent: Vector2::ZERO,
            out_tangent: Vector2::new(2.0, -4.0),
            mode: SplineTangentMode::Broken,
        },
        SplinePoint2D {
            position: Vector2::new(4.0, 3.0),
            in_tangent: Vector2::new(-2.0, -4.0),
            out_tangent: Vector2::ZERO,
            mode: SplineTangentMode::Broken,
        },
    ];
    set_open_line(
        &mut terrain,
        [Vec2::new(-4.0, -3.0), Vec2::new(4.0, -3.0)]
            .map(|position| SplinePoint2D {
                position: position.to_script(),
                ..SplinePoint2D::default()
            })
            .to_vec(),
    );

    let ground = app.world.spawn();
    app.world.add_component(ground, terrain);
    if child {
        let parent = app.world.spawn();
        app.world
            .add_component(parent, Rigidbody2D::default().with_body_type(BodyType::Static));
        insert_transform(&mut app.world, parent, Vec2::ZERO);
        app.world.set_parent(ground, parent);
    }
    // The original collider lies below the curve, so leaving it unchanged
    // cannot support the ball at the curve's central minimum, y = 0.
    app.world.add_component(
        ground,
        Collider2D::default()
            .with_shape(ColliderShape2D::edge(vec![
                Vector2::new(-4.0, -3.0),
                Vector2::new(4.0, -3.0),
            ]))
            .unwrap(),
    );
    insert_transform(&mut app.world, ground, Vec2::ZERO);
    clock.advance(&mut app);
    app.update();
    set_open_line(
        &mut app.world.get_component_mut::<Terrain2D>(ground).unwrap(),
        curved_points,
    );

    let ball = app.world.spawn();
    // A ball rolling without slipping loses almost no energy, so undamped it
    // keeps rocking across the bowl's minimum instead of coming to rest.
    app.world.add_component(
        ball,
        Rigidbody2D::default()
            .with_linear_damping(2.0)
            .unwrap()
            .with_angular_damping(2.0)
            .unwrap(),
    );
    app.world.add_component(
        ball,
        Collider2D::default().with_shape(ColliderShape2D::circle(0.3)).unwrap(),
    );
    insert_transform(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut touched_ground = false;
    let mut settled = None;
    for step in 0..360 {
        clock.advance(&mut app);
        app.update();
        if let Some(events) = app.world.read_events::<CollisionEvent2D>() {
            touched_ground |= events.iter().any(|event| {
                matches!(event.phase, PhysicsEventPhase::Enter)
                    && ((event.entity_a == ball && event.entity_b == ground)
                        || (event.entity_a == ground && event.entity_b == ball))
            });
        }
        if step >= 300 {
            let position = app
                .world
                .get_component::<WorldTransform2D>(ball)
                .expect("ball transform after physics writeback")
                .position();
            assert!(
                position.is_finite() && position.x.abs() < 0.2 && (0.2..0.45).contains(&position.y),
                "ball should rest above the curve's minimum, got {position:?}"
            );
            let first_rest_position = *settled.get_or_insert(position);
            assert!(
                position.distance(first_rest_position) < 0.025,
                "ball should remain settled: first {first_rest_position:?}, now {position:?}"
            );
        }
    }
    assert!(touched_ground, "ball should contact the curved terrain");
}
