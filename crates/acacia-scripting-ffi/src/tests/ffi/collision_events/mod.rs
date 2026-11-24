use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};

use super::*;

mod registry;

#[test]
#[cfg(feature = "acacia-physics3d")]
fn collision_event_kind_3d_encoding() {
    use acacia_physics3d::events::CollisionEventKind3D;

    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn collision_event_kind_2d_encoding() {
    use acacia_physics2d::events::CollisionEventKind2D;

    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics3d")]
fn trigger_event_kind_3d_encoding() {
    use acacia_physics3d::events::TriggerEventKind3D;

    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn trigger_event_kind_2d_encoding() {
    use acacia_physics2d::events::TriggerEventKind2D;

    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Exit),
        2
    );
}

extern "C" fn unexpected_dispatch(_packet: *mut u8, _packet_len: u32) -> u32 {
    u32::MAX
}

fn world_with_dispatcher() -> World {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(unexpected_dispatch),
    });
    world
}

fn insert_stored_script(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    enabled: bool,
) {
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, CallbackMask::ALL);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("test script insertion");
    acacia_scripting_core::managed_component::attach(world, entity, script_type_id, enabled);
}

#[test]
fn collision_fallback_matches_execution_and_registration_order() {
    const FINGERPRINT: u64 = 0x901f_0538_a749_8c62;

    let mut world = World::new();
    let entity = world.spawn();
    let first = ScriptTypeId(1);
    let second = ScriptTypeId(2);
    let third = ScriptTypeId(3);
    let disabled = ScriptTypeId(4);
    let neutralized = ScriptTypeId(5);
    let orphan = ScriptTypeId(99);
    let mut type_map = ScriptTypeMap::new();
    for (script_type_id, name, execution_order) in [
        (first, "First", 10),
        (second, "Second", -5),
        (third, "Third", -5),
        (disabled, "Disabled", -10),
        (neutralized, "Neutralized", -20),
    ] {
        type_map.register(
            script_type_id,
            name.to_owned(),
            FINGERPRINT,
            CallbackMask::ALL,
        );
        type_map.set_execution_order(script_type_id, execution_order);
    }
    world.insert_resource(type_map);
    world.insert_resource(ManagedScriptStore::new());

    insert_stored_script(&mut world, entity, first, 11, true);
    insert_stored_script(&mut world, entity, orphan, 99, true);
    insert_stored_script(&mut world, entity, third, 33, true);
    insert_stored_script(&mut world, entity, second, 22, true);
    insert_stored_script(&mut world, entity, disabled, 44, false);
    insert_stored_script(&mut world, entity, neutralized, 0, true);

    assert_eq!(
        super::dispatch::enabled_script_handles(&mut world, entity),
        vec![22, 33, 11]
    );
}

#[test]
fn collision_fallback_requires_registered_type_metadata() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert_resource(ManagedScriptStore::new());
    insert_stored_script(&mut world, entity, ScriptTypeId(1), 11, true);

    assert!(super::dispatch::enabled_script_handles(&mut world, entity).is_empty());
}

#[test]
fn dispatch_collision_events_3d_noop_without_physics_world() {
    dispatch_collision_events_3d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_3d_noop_without_physics_world() {
    dispatch_trigger_events_3d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_collision_events_2d_noop_without_physics_world() {
    dispatch_collision_events_2d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_2d_noop_without_physics_world() {
    dispatch_trigger_events_2d(&mut world_with_dispatcher());
}
