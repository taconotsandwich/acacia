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
    let falling = spawn_body(&mut app, Vec3::new(0.0, 10.0, 0.0));
    app.world.add_component(falling, Rigidbody3D::default());
    // With no gravity and no velocity, this body rests where it was put.
    spawn_body(&mut app, Vec3::new(5.0, 0.0, 0.0));
    let fixed = spawn_body(&mut app, Vec3::new(-5.0, 0.0, 0.0));
    app.world.add_component(
        fixed,
        Rigidbody3D {
            body_type: BodyType3D::Static,
            ..Rigidbody3D::default()
        },
    );
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert_eq!(changed_since::<LocalTransform3D>(&app, cursor), [falling]);
    assert_eq!(changed_since::<GlobalTransform3D>(&app, cursor), [falling]);
}

#[test]
fn writeback_rewrites_a_resting_body_under_a_falling_parent() {
    // The child's world pose stays put while its parent falls away, so only
    // its local pose changes, and writeback still has to write it.
    let mut app = ticking_app();
    let parent = spawn_body(&mut app, Vec3::new(0.0, 10.0, 0.0));
    app.world.add_component(parent, Rigidbody3D::default());
    let child = spawn_body(&mut app, Vec3::new(5.0, 10.0, 0.0));
    app.world.set_parent(child, parent);
    app.world
        .add_component(child, make_transform(Vec3::new(5.0, 0.0, 0.0)));
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert!(changed_since::<LocalTransform3D>(&app, cursor).contains(&child));
    let parent_y = app
        .world
        .get::<GlobalTransform3D>(parent)
        .map(|transform| transform.position.y)
        .unwrap();
    let child_local = app
        .world
        .get::<LocalTransform3D>(child)
        .map(|transform| transform.position)
        .unwrap();
    assert!(
        parent_y < 10.0,
        "parent should have fallen, y was {parent_y}"
    );
    assert!(
        (child_local - Vec3::new(5.0, 10.0 - parent_y, 0.0)).length() < 1e-4,
        "child local should follow the falling parent. parent y={parent_y} local={child_local:?}"
    );
}
