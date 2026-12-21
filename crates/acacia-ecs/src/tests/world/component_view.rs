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
        assert_eq!(positions.get_mut(dead), None);

        let delta = *vel_ref.get(e1).unwrap();
        let pos = positions.get_mut(e1).unwrap();
        pos.x += delta.x;
        assert_eq!(positions.as_ref().get(e1).unwrap().x, 5.0);
    }

    let mut changed = Vec::new();
    world.query_each_tracked::<(Entity, &Position), Active, Changed<Position>>(&mut reader, |(e, p)| {
        changed.push((e, p.x));
    });
    assert_eq!(changed, vec![(e1, 5.0)]);
}
