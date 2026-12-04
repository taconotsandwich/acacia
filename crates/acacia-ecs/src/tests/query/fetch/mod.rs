use alloc::vec::Vec;

use acacia_core::Entity;

use super::*;
use crate::component::Health;
use crate::world::World;

#[test]
fn split_entity_fetch_reads_each_row_from_the_part_that_holds_it() {
    let mut world = World::new();
    world.register_component::<Health>("Health");
    let entities: Vec<Entity> = (0..5)
        .map(|hp| {
            let entity = world.spawn();
            world.insert(entity, Health { hp });
            entity
        })
        .collect();
    let (archetype, _) = world.entity_location(entities[0]).expect("live entity");
    let table = world.archetypes().get(archetype);
    assert_eq!(table.len(), entities.len());

    let mut guard = <Entity as WorldQuery>::init_guard(table, ChangeCursor::START, ActivityPolicyKind::IncludeInactive);
    let fetch = <Entity as WorldQuery>::fetch_mut(&mut guard);
    let (mut head, rest) = <Entity as WorldQuery>::split_fetch(fetch, 2);
    let (mut middle, mut tail) = <Entity as WorldQuery>::split_fetch(rest, 1);

    for &entity in &entities {
        let (_, row) = world.entity_location(entity).expect("live entity");
        let part = match row {
            0 | 1 => &mut head,
            2 => &mut middle,
            _ => &mut tail,
        };
        assert_eq!(<Entity as WorldQuery>::fetch(part, row), entity);
    }
}
