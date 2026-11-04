use super::*;

#[test]
fn added_filter_matches_spawned_entities() {
    let mut world = World::new();
    let e1 = world.spawn();
    world.insert(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut added = Vec::new();
    world.query_each::<(Entity, &Position), Active, Added<Position>>(|(entity, _pos)| {
        added.push(entity);
    });
    assert_eq!(
        added.len(),
        2,
        "both newly spawned entities should be added"
    );
    assert!(added.contains(&e1));
    assert!(added.contains(&e2));
}

#[test]
fn added_filter_matches_after_archetype_move() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(
        e,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    // Add Velocity, which triggers an archetype move. Only the new
    // component is added in the destination archetype.
    world.insert(
        e,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let mut found_vel = false;
    world.query_each_tracked::<(Entity, &Velocity), Active, Added<Velocity>>(
        &mut reader,
        |(entity, _vel)| {
            assert_eq!(entity, e);
            found_vel = true;
        },
    );
    assert!(
        found_vel,
        "Velocity should be marked as added after archetype move"
    );
}

#[test]
fn added_filter_excludes_non_added_entities() {
    let mut world = World::new();
    let e1 = world.spawn();
    world.insert(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    // Spawn e2 fresh -- only e2 should be "added".
    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut added = Vec::new();
    world.query_each_tracked::<(Entity, &Position), Active, Added<Position>>(
        &mut reader,
        |(entity, _pos)| {
            added.push(entity);
        },
    );
    assert_eq!(added.len(), 1, "only the newly added entity should match");
    assert_eq!(added[0], e2);
}

#[test]
fn tracked_reader_consumes_added_changes() {
    let mut world = World::new();
    let mut reader = ChangeReader::from_start();
    let e = world.spawn();
    world.insert(
        e,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut count_before = 0;
    world.query_each_tracked::<&Position, Active, Added<Position>>(&mut reader, |_pos| {
        count_before += 1;
    });
    assert_eq!(count_before, 1, "added change should be visible once");

    let mut count_after = 0;
    world.query_each_tracked::<&Position, Active, Added<Position>>(&mut reader, |_pos| {
        count_after += 1;
    });
    assert_eq!(
        count_after, 0,
        "the reader should not observe the same addition twice"
    );
}

#[test]
fn reading_a_component_exclusively_records_no_change() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    let mut reader = ChangeReader::from_cursor(world.change_cursor());
    assert_eq!(
        world.read_component::<Position>(entity).map(|p| p.x),
        Some(1.0)
    );
    let mut changed = 0;
    world.query_each_tracked::<&Position, Active, Changed<Position>>(&mut reader, |_| {
        changed += 1;
    });
    assert_eq!(changed, 0, "a read is not a change");
    world.get_component_mut::<Position>(entity).unwrap().x = 2.0;
    world.query_each_tracked::<&Position, Active, Changed<Position>>(&mut reader, |_| {
        changed += 1;
    });
    assert_eq!(changed, 1, "a write after the read still is");
    world.despawn(entity);
    assert!(world.read_component::<Position>(entity).is_none());
}

#[test]
fn changed_filter_skips_clean_chunks_before_row_checks() {
    let mut world = World::new();
    let mut entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 3);
    for hp in 0..(CHANGE_CHUNK_ROWS * 3) {
        let entity = world.spawn();
        world.insert(entity, Health { hp: hp as u32 });
        entities.push(entity);
    }

    let mut reader = ChangeReader::from_cursor(world.change_cursor());
    let changed_entity = entities[CHANGE_CHUNK_ROWS + 6];
    world
        .get_component_mut::<Health>(changed_entity)
        .unwrap()
        .hp += 1;
    let added_only_entity = world.spawn();
    world.insert(added_only_entity, Health { hp: 500 });
    CHANGED_ROW_CHECKS.store(0, Ordering::SeqCst);

    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, Active, CountingChangedHealth>(&mut reader, |entity| {
        seen.push(entity);
    });

    assert_eq!(seen, vec![changed_entity]);
    assert_eq!(CHANGED_ROW_CHECKS.load(Ordering::SeqCst), CHANGE_CHUNK_ROWS);
}

#[test]
fn added_filter_uses_only_added_chunk_summary() {
    let mut world = World::new();
    let mut existing_entities = Vec::with_capacity(CHANGE_CHUNK_ROWS * 2);
    for hp in 0..(CHANGE_CHUNK_ROWS * 2) {
        let entity = world.spawn();
        world.insert(entity, Health { hp: hp as u32 });
        existing_entities.push(entity);
    }

    let mut reader = ChangeReader::from_cursor(world.change_cursor());
    world
        .get_component_mut::<Health>(existing_entities[0])
        .unwrap()
        .hp += 1;
    let added_entity = world.spawn();
    world.insert(added_entity, Health { hp: 999 });
    ADDED_ROW_CHECKS.store(0, Ordering::SeqCst);

    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, Active, CountingAddedHealth>(&mut reader, |entity| {
        seen.push(entity);
    });

    assert_eq!(seen, vec![added_entity]);
    assert_eq!(ADDED_ROW_CHECKS.load(Ordering::SeqCst), 1);
}
