use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::dispatch::ScriptDispatcher;
#[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
use acacia_scripting_core::managed_dispatch::{
    DispatchCollisionBatchEntry, DispatchControlBatch, dispatch_controls,
};
#[cfg(feature = "acacia-physics2d")]
use acacia_scripting_core::script_packet::DispatchContactPoint2D;
#[cfg(feature = "acacia-physics3d")]
use acacia_scripting_core::script_packet::DispatchContactPoint3D;
#[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
use acacia_scripting_core::script_packet::DispatchTriggerEntry;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

#[cfg(feature = "acacia-physics2d")]
use acacia_physics2d::{
    CollisionEvent2D, CollisionEventKind2D, PhysicsWorlds2D, TriggerEvent2D, TriggerEventKind2D,
};
#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::PhysicsWorld3D;
#[cfg(feature = "acacia-physics3d")]
use acacia_physics3d::events::{
    CollisionEvent3D, CollisionEventKind3D, TriggerEvent3D, TriggerEventKind3D,
};

#[cfg(feature = "acacia-physics3d")]
pub(super) fn collision_event_kind_3d_to_u8(kind: CollisionEventKind3D) -> u8 {
    match kind {
        CollisionEventKind3D::Enter => 0,
        CollisionEventKind3D::Stay => 1,
        CollisionEventKind3D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics2d")]
pub(super) fn collision_event_kind_2d_to_u8(kind: CollisionEventKind2D) -> u8 {
    match kind {
        CollisionEventKind2D::Enter => 0,
        CollisionEventKind2D::Stay => 1,
        CollisionEventKind2D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics3d")]
pub(super) fn trigger_event_kind_3d_to_u8(kind: TriggerEventKind3D) -> u8 {
    match kind {
        TriggerEventKind3D::Enter => 0,
        TriggerEventKind3D::Stay => 1,
        TriggerEventKind3D::Exit => 2,
    }
}

#[cfg(feature = "acacia-physics2d")]
pub(super) fn trigger_event_kind_2d_to_u8(kind: TriggerEventKind2D) -> u8 {
    match kind {
        TriggerEventKind2D::Enter => 0,
        TriggerEventKind2D::Stay => 1,
        TriggerEventKind2D::Exit => 2,
    }
}

pub fn entity_bits(entity: Entity) -> u64 {
    (entity.generation() as u64) << 32 | entity.index() as u64
}

pub fn has_managed_dispatch(world: &World) -> bool {
    world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
        .is_some()
}

pub fn enabled_script_handles(world: &mut World, entity: Entity) -> Vec<u64> {
    if !world.is_alive(entity) {
        return Vec::new();
    }
    if let Some(handles) = crate::systems::indexed_handles_for_entity(world, entity, true) {
        return handles;
    }
    let (Some(type_map), Some(store)) = (
        world.get_resource::<ScriptTypeMap>(),
        world.get_resource::<ManagedScriptStore>(),
    ) else {
        return Vec::new();
    };

    let mut handles = type_map
        .iter_script_types()
        .enumerate()
        .filter_map(|(registration_index, script_type_id)| {
            let entry = store.get(entity, *script_type_id)?;
            let slot = entry.slot();
            (acacia_scripting_core::managed_component::is_enabled(world, entity, *script_type_id)
                && slot.gc_handle != 0)
                .then_some((
                    type_map.execution_order(*script_type_id),
                    registration_index,
                    slot.gc_handle,
                ))
        })
        .collect::<Vec<_>>();
    handles.sort_unstable_by_key(|(execution_order, registration_index, _)| {
        (*execution_order, *registration_index)
    });
    handles
        .into_iter()
        .map(|(_, _, gc_handle)| gc_handle)
        .collect()
}

#[cfg(feature = "acacia-physics3d")]
fn package_dispatch_collision_events_3d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    // Non-draining: `physics_publish_events_3d` owns the drain and runs after
    // this set, so the ECS event streams and the managed callbacks both see
    // every event exactly once.
    let events: Vec<CollisionEvent3D> = match world.get_resource::<PhysicsWorld3D>() {
        Some(physics_world) => physics_world.collision_events().to_vec(),
        None => return,
    };
    let mut entries = Vec::new();
    let mut contacts = Vec::new();
    for event in &events {
        let event_contacts = event
            .contact_points
            .iter()
            .map(|contact| DispatchContactPoint3D {
                position_x: contact.position.x,
                position_y: contact.position.y,
                position_z: contact.position.z,
                normal_x: contact.normal.x,
                normal_y: contact.normal.y,
                normal_z: contact.normal.z,
                penetration: contact.penetration,
                impulse: contact.impulse,
            })
            .collect::<Vec<_>>();
        let contacts_count =
            u32::try_from(event_contacts.len()).expect("3D contact count exceeds u32");
        let kind = collision_event_kind_3d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            for gc_handle in enabled_script_handles(world, entity) {
                entries.push(DispatchCollisionBatchEntry {
                    gc_handle,
                    entity_bits: self_bits,
                    other_entity_bits: other_bits,
                    contacts_count,
                    impulse0: event.total_normal_impulse,
                    impulse1: 0.0,
                    kind,
                });
                contacts.extend_from_slice(&event_contacts);
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(
        world,
        &[DispatchControlBatch::Collision3D { entries, contacts }],
    );
}

#[cfg(feature = "acacia-physics2d")]
fn package_dispatch_collision_events_2d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    let events: Vec<CollisionEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.collision_events().iter().cloned())
            .collect(),
        None => return,
    };
    let mut entries = Vec::new();
    let mut contacts = Vec::new();
    for event in &events {
        let event_contacts = event
            .contact_points
            .iter()
            .map(|contact| DispatchContactPoint2D {
                position_x: contact.position.x,
                position_y: contact.position.y,
                normal_x: contact.normal.x,
                normal_y: contact.normal.y,
                penetration: contact.penetration,
                impulse: contact.impulse,
            })
            .collect::<Vec<_>>();
        let contacts_count =
            u32::try_from(event_contacts.len()).expect("2D contact count exceeds u32");
        let kind = collision_event_kind_2d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            for gc_handle in enabled_script_handles(world, entity) {
                entries.push(DispatchCollisionBatchEntry {
                    gc_handle,
                    entity_bits: self_bits,
                    other_entity_bits: other_bits,
                    contacts_count,
                    impulse0: event.total_normal_impulse,
                    impulse1: event.total_tangent_impulse,
                    kind,
                });
                contacts.extend_from_slice(&event_contacts);
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(
        world,
        &[DispatchControlBatch::Collision2D { entries, contacts }],
    );
}

#[cfg(feature = "acacia-physics3d")]
fn package_dispatch_trigger_events_3d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    // Non-draining: see `dispatch_collision_events_3d`.
    let events: Vec<TriggerEvent3D> = match world.get_resource::<PhysicsWorld3D>() {
        Some(physics_world) => physics_world.trigger_events().to_vec(),
        None => return,
    };
    let mut entries = Vec::new();
    for event in &events {
        let kind = trigger_event_kind_3d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            entries.extend(
                enabled_script_handles(world, entity)
                    .into_iter()
                    .map(|gc_handle| DispatchTriggerEntry {
                        gc_handle,
                        entity_bits: self_bits,
                        other_entity_bits: other_bits,
                        kind,
                    }),
            );
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(world, &[DispatchControlBatch::Trigger3D { entries }]);
}

#[cfg(feature = "acacia-physics2d")]
fn package_dispatch_trigger_events_2d(world: &mut World) {
    if !has_managed_dispatch(world) {
        return;
    }
    let events: Vec<TriggerEvent2D> = match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => worlds
            .iter()
            .flat_map(|(_, physics_world)| physics_world.trigger_events().iter().cloned())
            .collect(),
        None => return,
    };
    let mut entries = Vec::new();
    for event in &events {
        let kind = trigger_event_kind_2d_to_u8(event.kind);
        let entity_a_bits = entity_bits(event.entity_a);
        let entity_b_bits = entity_bits(event.entity_b);
        for (entity, self_bits, other_bits) in [
            (event.entity_a, entity_a_bits, entity_b_bits),
            (event.entity_b, entity_b_bits, entity_a_bits),
        ] {
            entries.extend(
                enabled_script_handles(world, entity)
                    .into_iter()
                    .map(|gc_handle| DispatchTriggerEntry {
                        gc_handle,
                        entity_bits: self_bits,
                        other_entity_bits: other_bits,
                        kind,
                    }),
            );
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(world, &[DispatchControlBatch::Trigger2D { entries }]);
}

#[derive(Clone, Copy, Default)]
pub struct CollisionDispatchHooks {
    pub collision_3d: Option<fn(&mut World)>,
    pub trigger_3d: Option<fn(&mut World)>,
    pub collision_2d: Option<fn(&mut World)>,
    pub trigger_2d: Option<fn(&mut World)>,
}

static DISPATCH: crate::package_hooks::Registry<CollisionDispatchHooks> =
    crate::package_hooks::Registry::new();

pub fn register_collision_dispatch<Owner: 'static>(hooks: CollisionDispatchHooks) {
    DISPATCH.register::<Owner>(hooks);
}

fn registered_dispatch() -> Vec<CollisionDispatchHooks> {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-physics3d")]
        {
            struct Physics3d;
            register_collision_dispatch::<Physics3d>(CollisionDispatchHooks {
                collision_3d: Some(package_dispatch_collision_events_3d),
                trigger_3d: Some(package_dispatch_trigger_events_3d),
                ..Default::default()
            });
        }
        #[cfg(feature = "acacia-physics2d")]
        {
            struct Physics2d;
            register_collision_dispatch::<Physics2d>(CollisionDispatchHooks {
                collision_2d: Some(package_dispatch_collision_events_2d),
                trigger_2d: Some(package_dispatch_trigger_events_2d),
                ..Default::default()
            });
        }
    });
    DISPATCH.callbacks()
}

pub fn dispatch_collision_events_2d(world: &mut World) {
    for hook in registered_dispatch() {
        if let Some(callback) = hook.collision_2d {
            callback(world);
        }
    }
}

pub fn dispatch_collision_events_3d(world: &mut World) {
    for hook in registered_dispatch() {
        if let Some(callback) = hook.collision_3d {
            callback(world);
        }
    }
}

pub fn dispatch_trigger_events_2d(world: &mut World) {
    for hook in registered_dispatch() {
        if let Some(callback) = hook.trigger_2d {
            callback(world);
        }
    }
}

pub fn dispatch_trigger_events_3d(world: &mut World) {
    for hook in registered_dispatch() {
        if let Some(callback) = hook.trigger_3d {
            callback(world);
        }
    }
}
