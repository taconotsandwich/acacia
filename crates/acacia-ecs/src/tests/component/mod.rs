use super::*;

#[test]
fn component_trait_name() {
    assert_eq!(Position::name(), "Position");
    assert_eq!(Velocity::name(), "Velocity");
    assert_eq!(Health::name(), "Health");
    assert_eq!(Tag::name(), "Tag");
}

#[test]
fn derive_component_generates_name() {
    #[derive(Component)]
    struct DerivedStruct {
        _value: u32,
    }

    #[derive(Component)]
    struct DerivedUnit;

    assert_eq!(DerivedStruct::name(), "DerivedStruct");
    assert_eq!(DerivedUnit::name(), "DerivedUnit");
}

#[test]
fn insert_and_get_via_trait() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    assert_eq!(
        world.get::<Position>(e).as_deref(),
        Some(&Position {
            x: 1.0,
            y: 2.0,
            z: 3.0
        })
    );
}

#[test]
fn insert_multiple_components() {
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
    world.insert(e, Health { hp: 100 });

    assert!(world.get::<Position>(e).is_some());
    assert!(world.get::<Velocity>(e).is_some());
    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 100 }));
}

#[test]
fn insert_zst_tag() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Tag);
    assert_eq!(world.get::<Tag>(e).as_deref(), Some(&Tag));
}

#[test]
fn remove_via_trait() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 50 });
    assert!(world.remove::<Health>(e));
    assert!(world.get::<Health>(e).is_none());
}

#[test]
fn get_mut_via_trait() {
    let mut world = World::new();
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    if let Some(h) = world.get_mut::<Health>(e) {
        h.hp = 25;
    }

    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 25 }));
}
