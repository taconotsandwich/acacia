use super::*;

#[test]
fn query_state_caches_archetypes() {
    use super::QueryState;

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

    let state = QueryState::<&Position, Active>::new(&world);
    assert_eq!(state.matched_archetypes().len(), 1);
}

#[test]
fn query_state_initial_scan_includes_empty_archetype() {
    let mut world = World::new();
    let _ = world.spawn();

    let state = super::QueryState::<Entity, Active>::new(&world);

    assert_eq!(state.matched_archetypes(), &[ArchetypeId::EMPTY]);
}

#[test]
fn query_state_scans_only_appended_archetypes() {
    ARCHETYPE_CHECKS.store(0, Ordering::SeqCst);
    let mut world = World::new();
    let mut state = super::QueryState::<Entity, Active, CountingArchetypes>::new(&world);

    assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 1);
    assert_eq!(state.matched_archetypes(), &[ArchetypeId::EMPTY]);

    state.update_archetypes(world.archetypes());
    assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 1);

    let entity = world.spawn();
    world.insert(
        entity,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    world.insert(
        entity,
        Velocity {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
    );

    state.update_archetypes(world.archetypes());
    assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 3);
    let expected: Vec<_> = world
        .archetypes()
        .tables_slice()
        .iter()
        .map(ArchetypeTable::id)
        .collect();
    assert_eq!(state.matched_archetypes(), expected);

    state.update_archetypes(world.archetypes());
    assert_eq!(ARCHETYPE_CHECKS.load(Ordering::SeqCst), 3);
    assert_eq!(state.matched_archetypes(), expected);
}

#[test]
fn query_state_detects_new_archetypes() {
    use super::QueryState;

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

    let mut state = QueryState::<&Position, Active>::new(&world);
    assert_eq!(state.matched_archetypes().len(), 1);

    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.insert(
        e2,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    state.update_archetypes(world.archetypes());
    assert_eq!(
        state.matched_archetypes().len(),
        2,
        "new archetype (Position+Velocity) should be matched"
    );
}

#[test]
fn query_option_mut_modifies() {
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
    world.insert(e1, Health { hp: 100 });

    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    world.query_each_mut::<(&Position, Option<&mut Health>), Active, ()>(|(_pos, health)| {
        if let Some(h) = health {
            h.hp = 42;
        }
    });

    assert_eq!(world.get::<Health>(e1).as_deref(), Some(&Health { hp: 42 }));
}

#[test]
fn query_unit_matches_all_non_empty() {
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
    world.insert(e2, Tag);

    let mut count = 0;
    world.query_each::<(), Active, ()>(|()| {
        count += 1;
    });
    assert!(
        count >= 2,
        "unit query should match all non-empty archetypes"
    );
}

// -----------------------------------------------------------------------
// Added<T> tests
// -----------------------------------------------------------------------
