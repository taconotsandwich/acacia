use super::*;
use crate::change_detection::ChangeReader;
use crate::query::{Active, Changed};

#[test]
fn component_views_allow_disjoint_reads_and_writes_and_track_changes() {
    let mut world = world_with_components();
    let e1 = world.spawn();
    world.add_component(e1, Position { x: 1.0, y: 2.0, z: 3.0 });
    world.add_component(e1, Velocity { x: 4.0, y: 5.0, z: 6.0 });
    let e2 = world.spawn();
    world.add_component(
        e2,
        Position {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
    );
    let dead = world.spawn();
    world.add_component(dead, Position { x: 9.0, y: 9.0, z: 9.0 });
    world.despawn(dead);

    let mut reader = ChangeReader::from_start();
    world.query_each_tracked::<(Entity, &Position), Active, Changed<Position>>(&mut reader, |_| {});

    {
        let velocities = world.component_view::<Velocity>();
        let mut positions = world.component_view_mut::<Position>();
        let vel_ref = velocities.as_ref();
        assert_eq!(vel_ref.get(e1), Some(&Velocity { x: 4.0, y: 5.0, z: 6.0 }));
        assert_eq!(vel_ref.get(e2), None);
        assert_eq!(positions.as_ref().get(dead), None);
        assert!(positions.get_mut(dead).is_none());

        let delta = *vel_ref.get(e1).unwrap();
        let mut pos = positions.get_mut(e1).unwrap();
        pos.x += delta.x;
        assert_eq!(positions.as_ref().get(e1).unwrap().x, 5.0);
    }

    let mut changed = Vec::new();
    world.query_each_tracked::<(Entity, &Position), Active, Changed<Position>>(&mut reader, |(e, p)| {
        changed.push((e, p.x));
    });
    assert_eq!(changed, vec![(e1, 5.0)]);
}

#[test]
fn a_mutable_view_marks_only_the_rows_written_through_it() {
    let mut world = world_with_components();
    let read = world.spawn();
    world.add_component(read, Position { x: 1.0, y: 2.0, z: 3.0 });
    let written = world.spawn();
    world.add_component(written, Position { x: 4.0, y: 5.0, z: 6.0 });
    let marked = world.spawn();
    world.add_component(marked, Position { x: 7.0, y: 8.0, z: 9.0 });
    let equal = world.spawn();
    world.add_component(equal, Position { x: 0.0, y: 0.0, z: 0.0 });

    let mut reader = ChangeReader::from_start();
    world.query_each_tracked::<(Entity, &Position), Active, Changed<Position>>(&mut reader, |_| {});

    {
        let mut positions = world.component_view_mut::<Position>();
        assert_eq!(positions.get_mut(read).map(|position| position.x), Some(1.0));
        positions.get_mut(written).unwrap().x = 40.0;
        positions.get_mut(marked).unwrap().mark_changed();
        let unchanged = Position { x: 0.0, y: 0.0, z: 0.0 };
        assert!(!positions.get_mut(equal).unwrap().write_if_changed(unchanged));
    }

    let mut changed = Vec::new();
    world.query_each_tracked::<(Entity, &Position), Active, Changed<Position>>(&mut reader, |(entity, position)| {
        changed.push((entity, position.x));
    });
    assert_eq!(changed, vec![(written, 40.0), (marked, 7.0)]);
}
