use super::*;

#[test]
fn query_single_component() {
    let mut world = World::new();
    let e1 = world.spawn();
    world.insert(
        e1,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
    );

    let mut positions = Vec::new();
    world.query_each::<&Position, Active, ()>(|pos| {
        positions.push(*pos);
    });
    assert_eq!(positions.len(), 2);
    assert!(positions.contains(&Position {
        x: 1.0,
        y: 2.0,
        z: 3.0
    }));
    assert!(positions.contains(&Position {
        x: 4.0,
        y: 5.0,
        z: 6.0
    }));
}

#[test]
fn query_tuple() {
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
    world.insert(
        e,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let mut count = 0;
    world.query_each::<(&Position, &Velocity), Active, ()>(|(pos, vel)| {
        assert_eq!(pos.x, 1.0);
        assert_eq!(vel.y, 1.0);
        count += 1;
    });
    assert_eq!(count, 1);
}

#[test]
fn query_mut_modifies() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    world.query_each_mut::<&mut Health, Active, ()>(|health| {
        health.hp = 50;
    });

    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 50 }));
}

#[test]
#[should_panic(expected = "attempted to write component")]
fn query_rejects_duplicate_mutable_component_in_tuple() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    world.query_each_mut::<(&mut Health, &mut Health), Active, ()>(|(_, _)| {});
}

#[test]
#[should_panic(expected = "after declaring a write")]
fn query_rejects_mutable_and_shared_same_component_in_tuple() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    world.query_each_mut::<(&mut Health, &Health), Active, ()>(|(_, _)| {});
}

#[test]
fn query_mut_with_added_filter_is_allowed() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 5 });

    let mut seen = 0;
    world.query_each_mut::<&mut Health, Active, Added<Health>>(|health| {
        health.hp += 1;
        seen += 1;
    });

    assert_eq!(seen, 1);
    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 6 }));
}

#[test]
fn query_option_includes_missing() {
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
    world.insert(
        e1,
        Velocity {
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

    let mut results = Vec::new();
    world.query_each::<(&Position, Option<&Velocity>), Active, ()>(|(pos, vel)| {
        results.push((pos.x, vel.is_some()));
    });
    assert_eq!(results.len(), 2);
}

#[test]
fn query_with_filter() {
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
    world.insert(e1, Tag);

    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut count = 0;
    world.query_each::<&Position, Active, With<Tag>>(|_pos| {
        count += 1;
    });
    assert_eq!(count, 1, "only e1 has Tag");
}

#[test]
fn query_without_filter() {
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
    world.insert(e1, Tag);

    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut count = 0;
    world.query_each::<&Position, Active, Without<Tag>>(|_pos| {
        count += 1;
    });
    assert_eq!(count, 1, "only e2 lacks Tag");
}

#[test]
fn query_combined_filters() {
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
    world.insert(e1, Tag);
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
    world.insert(e2, Tag);

    let e3 = world.spawn();
    world.insert(
        e3,
        Position {
            x: 3.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.insert(e3, Health { hp: 50 });

    let mut count = 0;
    world.query_each::<&Position, Active, (With<Tag>, Without<Health>)>(|_pos| {
        count += 1;
    });
    assert_eq!(count, 1, "only e2 has Tag but not Health");
}

#[test]
fn query_entity_fetch() {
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

    let mut entities = Vec::new();
    world.query_each::<(Entity, &Position), Active, ()>(|(entity, _pos)| {
        entities.push(entity);
    });
    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0], e1);
}

#[test]
fn query_empty_result() {
    let mut world = World::new();
    world.spawn();

    let mut count = 0;
    world.query_each::<&Position, Active, ()>(|_pos| {
        count += 1;
    });
    assert_eq!(count, 0);
}

#[test]
fn query_multiple_archetypes() {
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
    world.insert(
        e2,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let mut count = 0;
    world.query_each::<&Position, Active, ()>(|_pos| {
        count += 1;
    });
    assert_eq!(count, 2, "should find Position in both archetypes");
}
