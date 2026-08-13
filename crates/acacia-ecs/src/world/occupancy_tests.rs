use acacia_core::ComponentTypeId;

use crate::command::{CommandQueue, Commands};
use crate::world_access::WorldAccess;

use super::World;

#[derive(Clone, acacia_derive::Component)]
struct OccupancyA(u32);

#[derive(Clone, acacia_derive::Component)]
struct OccupancyB(u32);

fn register_components(world: &mut World) {
    world.register_clonable_component::<OccupancyA>("OccupancyA");
    world.register_clonable_component::<OccupancyB>("OccupancyB");
}

fn assert_active_matches_nonempty(world: &World) {
    let expected: Vec<_> = world
        .archetypes()
        .tables_iter()
        .filter(|table| !table.is_empty())
        .map(|table| table.id())
        .collect();
    assert_eq!(world.archetypes().active_ids(), expected);
}

#[test]
fn occupancy_tracks_one_and_multi_row_structural_transitions() {
    let mut world = World::new();
    register_components(&mut world);
    assert_active_matches_nonempty(&world);

    let first = world.spawn();
    assert_active_matches_nonempty(&world);
    let second = world.spawn();
    assert_active_matches_nonempty(&world);

    world.add_component(first, OccupancyA(1));
    assert_active_matches_nonempty(&world);
    world.add_component(second, OccupancyA(2));
    assert_active_matches_nonempty(&world);

    world.add_component(first, OccupancyB(11));
    assert_active_matches_nonempty(&world);
    world.add_component(second, OccupancyB(12));
    assert_active_matches_nonempty(&world);

    assert!(world.remove_component::<OccupancyA>(first));
    assert_active_matches_nonempty(&world);
    assert_eq!(world.get_component::<OccupancyB>(first).expect("B").0, 11);

    assert_eq!(
        world.remove_components_by_id(
            second,
            &[
                ComponentTypeId::of::<OccupancyA>(),
                ComponentTypeId::of::<OccupancyB>(),
            ],
        ),
        Ok(2)
    );
    assert_active_matches_nonempty(&world);

    assert!(world.remove_component::<OccupancyB>(first));
    assert_active_matches_nonempty(&world);
    assert!(world.get_component::<OccupancyA>(first).is_none());

    assert!(world.despawn(first));
    assert_active_matches_nonempty(&world);
    assert!(world.despawn(second));
    assert_active_matches_nonempty(&world);

    let reactivated = world.spawn();
    assert!(world.is_alive(reactivated));
    assert_active_matches_nonempty(&world);
}

#[test]
fn occupancy_survives_reserved_bundle_command_clone_and_snapshot_paths() {
    let mut world = World::new();
    register_components(&mut world);

    let reserved = world.reserve_entity();
    assert_active_matches_nonempty(&world);
    world.flush_reserved_entity(reserved);
    assert_active_matches_nonempty(&world);

    let reserved_with_component = world.reserve_entity();
    world.add_component(reserved_with_component, OccupancyA(3));
    assert_active_matches_nonempty(&world);
    world.flush_reserved_entity(reserved_with_component);
    assert_active_matches_nonempty(&world);

    let bundled = world.spawn_bundle((OccupancyA(4), OccupancyB(5)));
    assert_active_matches_nonempty(&world);
    world.insert_bundle(reserved, (OccupancyA(6), OccupancyB(7)));
    assert_active_matches_nonempty(&world);

    let mut queue = CommandQueue::new();
    let queued = {
        // SAFETY: this spawn scope alone uses `world` and its allocator until `commands` drops.
        let mut commands = unsafe {
            let cell = WorldAccess::from_world(&mut world);
            Commands::new(&mut queue, cell)
        };
        commands.spawn((OccupancyA(8), OccupancyB(9)))
    };
    assert!(world.is_alive(queued));
    assert_active_matches_nonempty(&world);
    queue.apply(&mut world);
    assert_active_matches_nonempty(&world);

    let component_type_ids = world.cloned_component_type_ids(bundled);
    let cloned = world.clone_single_entity(bundled, &component_type_ids);
    assert_eq!(world.get_component::<OccupancyA>(cloned).expect("A").0, 4);
    assert_active_matches_nonempty(&world);

    let snapshot = world.snapshot();
    assert_active_matches_nonempty(&world);
    assert_active_matches_nonempty(&snapshot);
    assert_eq!(
        snapshot.archetypes().active_ids(),
        world.archetypes().active_ids()
    );
}
