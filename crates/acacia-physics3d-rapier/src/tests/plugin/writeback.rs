use acacia_ecs::{Active, ChangeCursor, ChangeReader, Changed, Component};

use super::*;

/// Entities whose `T` changed since `cursor`.
fn changed_since<T: Component>(app: &App, cursor: ChangeCursor) -> Vec<Entity> {
    let mut reader = ChangeReader::from_cursor(cursor);
    let mut changed = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<T>>(&mut reader, |entity| {
            changed.push(entity);
        });
    changed
}

#[test]
fn writeback_marks_only_bodies_that_moved() {
    // A body the step leaves where it was keeps its transforms unmarked, so
    // propagation and change filters pass it by.
    let mut app = ticking_app();
    let falling = spawn_body(&mut app, Vector3::new(0.0, 10.0, 0.0));
    app.world.add_component(falling, Rigidbody3D::default());
    // With no gravity and no velocity, this body rests where it was put.
    spawn_body(&mut app, Vector3::new(5.0, 0.0, 0.0));
    let fixed = spawn_body(&mut app, Vector3::new(-5.0, 0.0, 0.0));
    app.world
        .add_component(fixed, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert_eq!(changed_since::<Transform3D>(&app, cursor), [falling]);
    assert_eq!(changed_since::<WorldTransform3D>(&app, cursor), [falling]);
}

#[test]
fn writeback_rewrites_a_resting_body_under_a_falling_parent() {
    // The child's world pose stays put while its parent falls away, so only
    // its local pose changes, and writeback still has to write it.
    let mut app = ticking_app();
    let parent = spawn_body(&mut app, Vector3::new(0.0, 10.0, 0.0));
    app.world.add_component(parent, Rigidbody3D::default());
    let child = spawn_body(&mut app, Vector3::new(5.0, 10.0, 0.0));
    app.world.set_parent(child, parent);
    app.world
        .add_component(child, make_transform(Vector3::new(5.0, 0.0, 0.0)));
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert!(changed_since::<Transform3D>(&app, cursor).contains(&child));
    let parent_y = app
        .world
        .get::<WorldTransform3D>(parent)
        .map(|transform| transform.position().y)
        .unwrap();
    let child_local = app
        .world
        .get::<Transform3D>(child)
        .map(|transform| transform.local_position())
        .unwrap();
    assert!(parent_y < 10.0, "parent should have fallen, y was {parent_y}");
    assert!(
        (child_local - Vector3::new(5.0, 10.0 - parent_y, 0.0)).length() < 1e-4,
        "child local should follow the falling parent. parent y={parent_y} local={child_local:?}"
    );
}

#[test]
fn game_clock_scale_zero_and_pause_freeze_fixed_step_physics_3d() {
    use acacia_app::{DefaultPlugins, Time};

    let mut app = make_app();
    app.add_plugins(DefaultPlugins);
    let e = spawn_body(&mut app, Vector3::new(0.0, 10.0, 0.0));
    app.world.add_component(e, Rigidbody3D::default());

    app.world.resource_mut::<Time>().set_time_scale(0.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    let frozen_y = app.world.get::<WorldTransform3D>(e).unwrap().position().y;
    assert!(
        (frozen_y - 10.0).abs() < 1e-6,
        "physics 3d must stay frozen while game clock scale is 0, got y={frozen_y}"
    );
    assert!(
        (app.world.resource::<Time>().unscaled_elapsed_time() - 0.1).abs() < 1e-6,
        "real clock must continue advancing while physics is frozen"
    );

    app.world.resource_mut::<Time>().set_time_scale(1.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    let moved_y = app.world.get::<WorldTransform3D>(e).unwrap().position().y;
    assert!(
        moved_y < 10.0,
        "physics 3d must step once game clock scale returns to 1.0, y={moved_y}"
    );

    app.world.resource_mut::<Time>().set_paused(true);
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    let paused_y = app.world.get::<WorldTransform3D>(e).unwrap().position().y;
    assert!(
        (paused_y - moved_y).abs() < 1e-6,
        "physics 3d must freeze while game clock is paused"
    );
}
