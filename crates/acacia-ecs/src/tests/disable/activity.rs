use super::*;
use crate::change_detection::ChangeReader;
use crate::component::Position;
use crate::query::policy::Active;

fn activity_changes(world: &World, reader: &mut ChangeReader) -> Vec<ActivityChange> {
    let read = world.change_read(reader);
    let mut changes: Vec<_> = world.iter_activity_changes(read).collect();
    changes.sort_by_key(|change| change.entity);
    reader.commit(read);
    changes
}

fn change(entity: Entity, active: bool) -> ActivityChange {
    ActivityChange {
        entity,
        active,
        despawned: false,
    }
}

fn active_entities(world: &World) -> Vec<Entity> {
    let mut active = Vec::new();
    world.query_each::<Entity, Active, ()>(|entity| active.push(entity));
    active.sort();
    active
}

#[test]
fn toggling_a_root_reports_the_whole_subtree() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(root, false);
    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![
            change(root, false),
            change(child, false),
            change(grandchild, false)
        ]
    );

    world.set_active(root, true);
    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![
            change(root, true),
            change(child, true),
            change(grandchild, true)
        ]
    );
    assert!(activity_changes(&world, &mut reader).is_empty());
}

#[test]
fn toggling_within_one_window_reports_the_latest_state() {
    let mut world = setup_world();
    let entity = world.spawn();
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(entity, false);
    world.set_active(entity, true);

    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![change(entity, true)]
    );
}

#[test]
fn toggles_hidden_by_an_inactive_ancestor_report_nothing() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    world.set_active(root, false);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(child, false);
    world.set_active(child, true);

    assert!(activity_changes(&world, &mut reader).is_empty());
    assert!(!world.is_active_in_hierarchy(child));
}

#[test]
fn enabling_a_parent_skips_a_self_disabled_child() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);
    world.set_active(child, false);
    world.set_active(root, false);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(root, true);

    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![change(root, true)]
    );
    assert_eq!(active_entities(&world), vec![root]);
}

#[test]
fn parenting_under_an_inactive_parent_deactivates_before_the_next_query() {
    let mut world = setup_world();
    let root = world.spawn();
    world.set_active(root, false);
    let child = world.spawn();
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_parent(child, root);

    assert!(active_entities(&world).is_empty());
    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![change(child, false)]
    );

    world.remove_parent(child);
    assert_eq!(active_entities(&world), vec![child]);
    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![change(child, true)]
    );
}

#[test]
fn archetype_moves_carry_inherited_activity_and_stamps() {
    let mut world = setup_world();
    world.register_component::<Position>("Position");
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());
    world.set_active(root, false);

    world.add_component(
        child,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    assert!(world.is_disabled_by_parent(child));
    assert_eq!(
        activity_changes(&world, &mut reader),
        vec![change(root, false), change(child, false)]
    );
}

#[test]
fn despawns_are_reported_until_the_frame_after_next() {
    let mut world = setup_world();
    let entity = world.spawn();
    let mut late_reader = ChangeReader::from_cursor(world.change_cursor());
    let mut reader = late_reader;

    world.despawn(entity);
    let despawned = ActivityChange {
        entity,
        active: false,
        despawned: true,
    };
    assert_eq!(activity_changes(&world, &mut reader), vec![despawned]);
    assert!(activity_changes(&world, &mut reader).is_empty());

    world.swap_events();
    let read = world.change_read(&late_reader);
    assert_eq!(
        world.iter_activity_changes(read).collect::<Vec<_>>(),
        vec![despawned]
    );

    world.swap_events();
    assert!(activity_changes(&world, &mut late_reader).is_empty());
}

#[test]
fn active_filter_skips_whole_chunks_and_keeps_partial_ones() {
    let mut world = setup_world();
    let inactive_root = world.spawn();
    world.set_active(inactive_root, false);
    let active_root = world.spawn();
    let children: Vec<Entity> = (0..150)
        .map(|_| {
            let child = world.spawn();
            world.set_parent(child, inactive_root);
            child
        })
        .collect();
    assert_eq!(active_entities(&world), vec![active_root]);

    // Reparenting overwrites `Parent` in place, so the rows stay put: one
    // active row in each full chunk and one in the partial last chunk.
    let freed = [children[3], children[64], children[149]];
    for child in freed {
        world.set_parent(child, active_root);
    }

    let mut expected = vec![active_root];
    expected.extend(freed);
    expected.sort();
    assert_eq!(active_entities(&world), expected);
}

#[test]
fn snapshots_keep_inherited_activity() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.set_disabled_by_parent(entity, true);

    let snapshot = world.snapshot();

    assert!(snapshot.is_disabled_by_parent(entity));
    assert!(!snapshot.is_active_in_hierarchy(entity));
}
