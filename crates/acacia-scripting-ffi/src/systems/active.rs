use acacia_ecs::world::World;
use acacia_ecs::Resource;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

use crate::lifecycle_graph::{
    dispatch_lifecycle_event_waves, ManagedLifecycleEvent, ManagedLifecycleEventWave,
};

use super::index::{ensure_dispatch_index, ScriptDispatchIndex};
use super::sequential::run_script_dispatch_scope;
use super::slots::ScriptDispatchScratch;

pub fn dispatch_active_transitions(world: &mut World) {
    if !ensure_dispatch_index(world) {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    scratch.transitions.clear();
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(world);
    index.collect_active_transitions(world, &mut scratch.transitions);
    world.insert_resource(index);

    if scratch.transitions.is_empty() {
        world.insert_resource(scratch);
        return;
    }
    let mut events = Vec::with_capacity(scratch.transitions.len());
    for (attachment, gc_handle, entity_bits, script_type_id, _callback_mask, active) in
        scratch.transitions.drain(..)
    {
        let current_attachment = world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .is_some_and(|store| {
                store
                    .get(attachment.key.entity, attachment.key.script_type_id)
                    .is_some_and(|entry| {
                        entry.attachment_identity() == attachment.attachment_identity
                            && entry.slot().gc_handle == gc_handle
                    })
            });
        if !current_attachment {
            continue;
        }
        world
            .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
            .set_lifecycle_active(attachment.key.entity, attachment.key.script_type_id, active);

        let control = if active {
            ScriptDispatchControl::Enable
        } else {
            ScriptDispatchControl::Disable
        };
        let entry = DispatchLifecycleEntry {
            gc_handle,
            entity_bits,
            script_type_id,
        };
        events.push(ManagedLifecycleEvent::new(control, entry));
    }
    dispatch_lifecycle_event_waves(world, &[ManagedLifecycleEventWave::new(events)]);
    world.insert_resource(scratch);
}

/// Marker resource recording that the activity observer is installed, so
/// [`install_script_activity_observer`] is idempotent per world.
#[derive(Default)]
struct ScriptActivityObserverInstalled;

impl Resource for ScriptActivityObserverInstalled {}

/// Register the managed activity observer on `world` (idempotent).
///
/// A deferred node toggle fires the managed `OnEnable` / `OnDisable` it causes
/// at the flush that applies it, in the same frame. A flush that runs while a
/// managed dispatch still holds the world leaves them to the next
/// `script_active_transitions` pass.
pub fn install_script_activity_observer(world: &mut World) {
    if world
        .get_resource::<ScriptActivityObserverInstalled>()
        .is_some()
    {
        return;
    }
    script_commands::register_activity_observer(world, |world, _root| {
        run_script_dispatch_scope(world, dispatch_active_transitions);
    });
    world.insert_resource(ScriptActivityObserverInstalled);
}
