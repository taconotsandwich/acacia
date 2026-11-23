#[test]
fn writeback_updates_global_transform() {
    // After one tick the writeback should set GlobalTransform2D to the
    // current rapier body pose, so the next FixedUpdate's sync sees it.
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
    app.update();
    let gt_after_tick = app
        .world
        .get_component::<GlobalTransform2D>(e)
        .map(|transform| *transform)
        .unwrap();
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let pw = worlds
        .get(WorldId2D(0))
        .unwrap();
    let (pose_pos, _pose_angle) = pw.body_pose(e).unwrap();
    assert!(
        (gt_after_tick.position.x - pose_pos.x).abs() < 1e-4
            && (gt_after_tick.position.y - pose_pos.y).abs() < 1e-4,
        "GlobalTransform2D must match rapier body pose after writeback: gt={:?}, pose=({}, {})",
        gt_after_tick.position,
        pose_pos.x,
        pose_pos.y
    );
}

#[test]
fn writeback_local_space_under_parent() {
    // Static parent (with Rigidbody2D, so it has a rapier body) at world
    // (10, 0). Dynamic child at world (10, 0). Tick under gravity. Child
    // falls; its LocalTransform2D should reflect parent-relative offset
    // (0, negative); its GlobalTransform2D.x stays at 10.
    let mut app = make_app();

    let parent = app.world.spawn();
    app.world.insert(
        parent,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Default::default()
        },
    );
    app.world.insert(parent, Collider2D::circle(0.1));
    app.world.insert(parent, local(Vec2::new(10.0, 0.0)));
    app.world.insert(parent, global(Vec2::new(10.0, 0.0)));

    let child = app.world.spawn();
    app.world.insert(child, Rigidbody2D::default());
    app.world.insert(child, Collider2D::circle(0.1));
    app.world.insert(child, local(Vec2::ZERO));
    app.world.insert(child, global(Vec2::new(10.0, 0.0)));
    app.world.set_parent(child, parent);

    for _ in 0..10 {
        app.update();
    }

    let child_global = app
        .world
        .get_component::<GlobalTransform2D>(child)
        .map(|transform| *transform)
        .unwrap();
    let child_local = app
        .world
        .get_component::<LocalTransform2D>(child)
        .map(|transform| *transform)
        .unwrap();
    assert!(
        (child_global.position.x - 10.0).abs() < 1e-3,
        "child x should stay at 10, was {}",
        child_global.position.x
    );
    assert!(
        child_local.position.y < 0.0,
        "child local y should be negative (relative to static parent), was {}",
        child_local.position.y
    );
    // Parent-relative x is zero (no horizontal motion); both parent and
    // child are at x=10 in world space.
    assert!(
        child_local.position.x.abs() < 1e-3,
        "child local x should be ~0, was {}",
        child_local.position.x
    );
}

#[test]
fn writeback_with_no_physics_parent() {
    // Parent is a pure-transform node (no Rigidbody2D). Child has a body.
    // Writeback should keep the body's world-space pose in GlobalTransform2D
    // while writing LocalTransform2D relative to the transform-only parent.
    let mut app = make_app();

    let parent = app.world.spawn();
    app.world.insert(parent, local(Vec2::new(5.0, 0.0)));
    app.world.insert(parent, global(Vec2::new(5.0, 0.0)));

    let child = app.world.spawn();
    app.world.insert(child, Rigidbody2D::default());
    app.world.insert(child, Collider2D::circle(0.5));
    app.world.insert(child, local(Vec2::ZERO));
    app.world.insert(child, global(Vec2::new(0.0, 10.0)));
    app.world.set_parent(child, parent);

    for _ in 0..5 {
        app.update();
    }

    let cg = app
        .world
        .get_component::<GlobalTransform2D>(child)
        .map(|transform| *transform)
        .unwrap();
    let cl = app
        .world
        .get_component::<LocalTransform2D>(child)
        .map(|transform| *transform)
        .unwrap();
    let pg = app
        .world
        .get_component::<GlobalTransform2D>(parent)
        .map(|transform| *transform)
        .unwrap();
    let body_pos = {
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        let w = worlds.get(WorldId2D(0)).unwrap();
        w.body_pose(child).unwrap().0
    };
    assert!(
        (cg.position - body_pos).length() < 1e-4,
        "global should stay at the rapier body pose. global={:?} body={:?}",
        cg.position,
        body_pos
    );
    assert!(
        ((pg.position + cl.position) - cg.position).length() < 1e-4,
        "local should be parent-relative. parent={:?} local={:?} global={:?}",
        pg.position,
        cl.position,
        cg.position
    );
    assert!(cg.position.y < 10.0, "child should have fallen");
}

/// Entities whose `T` changed since `cursor`.
fn changed_since<T: acacia_ecs::Component>(
    app: &App,
    cursor: acacia_ecs::ChangeCursor,
) -> Vec<Entity> {
    let mut reader = acacia_ecs::ChangeReader::from_cursor(cursor);
    let mut changed = Vec::new();
    app.world
        .query_each_tracked::<Entity, acacia_ecs::Active, acacia_ecs::Changed<T>>(
            &mut reader,
            |entity| changed.push(entity),
        );
    changed
}

#[test]
fn writeback_marks_only_bodies_that_moved() {
    // A body the step leaves where it was keeps its transforms unmarked, so
    // propagation and change filters pass it by.
    let mut app = ticking_app();
    let falling = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
    // With no gravity and no velocity, this body rests where it was put.
    spawn_floating(&mut app, Vec2::new(5.0, 0.0));
    let fixed = spawn_dynamic(&mut app, Vec2::new(-5.0, 0.0));
    app.world.insert(
        fixed,
        Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Rigidbody2D::default()
        },
    );
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert_eq!(changed_since::<LocalTransform2D>(&app, cursor), [falling]);
    assert_eq!(changed_since::<GlobalTransform2D>(&app, cursor), [falling]);
}

#[test]
fn writeback_rewrites_a_resting_body_under_a_falling_parent() {
    // The child's world pose stays put while its parent falls away, so only
    // its local pose changes, and writeback still has to write it.
    let mut app = ticking_app();
    let parent = spawn_dynamic(&mut app, Vec2::new(0.0, 10.0));
    let child = spawn_floating(&mut app, Vec2::new(5.0, 10.0));
    app.world.set_parent(child, parent);
    app.world.insert(child, local(Vec2::new(5.0, 0.0)));
    app.update();

    let cursor = app.world.change_cursor();
    app.update();

    assert!(changed_since::<LocalTransform2D>(&app, cursor).contains(&child));
    let parent_y = app
        .world
        .get_component::<GlobalTransform2D>(parent)
        .map(|transform| transform.position.y)
        .unwrap();
    let child_local = app
        .world
        .get_component::<LocalTransform2D>(child)
        .map(|transform| transform.position)
        .unwrap();
    assert!(parent_y < 10.0, "parent should have fallen, y was {parent_y}");
    assert!(
        (child_local - Vec2::new(5.0, 10.0 - parent_y)).length() < 1e-4,
        "child local should follow the falling parent. parent y={parent_y} local={child_local:?}"
    );
}

#[test]
fn despawn_cleans_up_rapier_handles() {
    let mut app = make_app();
    let e1 = spawn_dynamic(&mut app, Vec2::ZERO);
    let _e2 = spawn_dynamic(&mut app, Vec2::new(1.0, 0.0));
    let e3 = spawn_dynamic(&mut app, Vec2::new(2.0, 0.0));
    app.update();
    assert_eq!(
        app.world
            .resource::<PhysicsWorlds2D>()
            .get(WorldId2D(0))
            .unwrap()
            .body_count(),
        3
    );
    app.world.despawn(e1);
    app.world.despawn(e3);
    app.update();
    let w = app.world.resource::<PhysicsWorlds2D>();
    let w0 = w.get(WorldId2D(0)).unwrap();
    assert_eq!(w0.body_count(), 1);
    assert!(!w0.has_body(e1));
    assert!(!w0.has_body(e3));
}
