//! 2D shape terrain colliders in a live rapier world.

use acacia_app::{App, ControlledClock};
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World};
use acacia_node::NodePlugin;
use acacia_physics2d::{
    BodyType2D, Collider2D, ColliderProps2D, CollisionEvent2D, CollisionEventKind2D, Rigidbody2D,
};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_terrain::terrain2d::{ShapePoint, ShapeTangentMode, Terrain2D, TerrainPlugin2D};
use glam::Vec2;

fn insert_transform(world: &mut World, entity: Entity, position: Vec2) {
    world.add_component(
        entity,
        LocalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    world.add_component(
        entity,
        GlobalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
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
        frame_delta_secs: 1.0 / 60.0,
        fixed_delta_secs: Some(1.0 / 60.0),
    };
    clock
        .install(&mut app)
        .expect("valid fixed simulation clock");

    let mut terrain = Terrain2D::default();
    terrain.is_open_ended = true;
    terrain.collider_detail = 32;
    let curved_points = [
        ShapePoint::curved(
            Vec2::new(-4.0, 3.0),
            Vec2::ZERO,
            Vec2::new(2.0, -4.0),
            ShapeTangentMode::Broken,
        ),
        ShapePoint::curved(
            Vec2::new(4.0, 3.0),
            Vec2::new(-2.0, -4.0),
            Vec2::ZERO,
            ShapeTangentMode::Broken,
        ),
    ];
    terrain
        .set_points(&[
            ShapePoint::linear(Vec2::new(-4.0, -3.0)),
            ShapePoint::linear(Vec2::new(4.0, -3.0)),
        ])
        .expect("valid initial ground");

    let ground = app.world.spawn();
    app.world.add_component(ground, terrain);
    if child {
        let parent = app.world.spawn();
        app.world.add_component(
            parent,
            Rigidbody2D {
                body_type: BodyType2D::Static,
                ..Rigidbody2D::default()
            },
        );
        insert_transform(&mut app.world, parent, Vec2::ZERO);
        app.world.set_parent(ground, parent);
    }
    // The original collider lies below the curve, so leaving it unchanged
    // cannot support the ball at the curve's central minimum, y = 0.
    app.world.add_component(
        ground,
        Collider2D::edge(vec![Vec2::new(-4.0, -3.0), Vec2::new(4.0, -3.0)]),
    );
    app.world.add_component(ground, ColliderProps2D::default());
    insert_transform(&mut app.world, ground, Vec2::ZERO);
    clock.advance(&mut app);
    app.update();
    app.world
        .get_component_mut::<Terrain2D>(ground)
        .unwrap()
        .set_points(&curved_points)
        .expect("edit the existing ground into a curve");

    let ball = app.world.spawn();
    // A ball rolling without slipping loses almost no energy, so undamped it
    // keeps rocking across the bowl's minimum instead of coming to rest.
    app.world.add_component(
        ball,
        Rigidbody2D {
            linear_damping: 2.0,
            angular_damping: 2.0,
            ..Rigidbody2D::default()
        },
    );
    app.world.add_component(ball, Collider2D::circle(0.3));
    app.world.add_component(ball, ColliderProps2D::default());
    insert_transform(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut touched_ground = false;
    let mut settled = None;
    for step in 0..360 {
        clock.advance(&mut app);
        app.update();
        if let Some(events) = app.world.read_events::<CollisionEvent2D>() {
            touched_ground |= events.iter().any(|event| {
                matches!(event.kind, CollisionEventKind2D::Enter)
                    && ((event.entity_a == ball && event.entity_b == ground)
                        || (event.entity_a == ground && event.entity_b == ball))
            });
        }
        if step >= 300 {
            let position = app
                .world
                .get_component::<GlobalTransform2D>(ball)
                .expect("ball transform after physics writeback")
                .position;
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
