use acacia_ecs::world::World;
use acacia_scripting_core::managed_dispatch::{dispatch_controls, DispatchControlBatch};
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

use super::index::{ensure_dispatch_index, ScriptDispatchIndex};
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
    let mut controls = Vec::with_capacity(scratch.transitions.len() + 2);
    controls.push(DispatchControlBatch::Empty(
        ScriptDispatchControl::BeginFrame,
    ));
    for (attachment, gc_handle, entity_bits, script_type_id, _callback_mask, active) in
        scratch.transitions.drain(..)
    {
        let current_attachment = world
            .get_resource::<acacia_scripting_core::ManagedScriptStore>()
            .and_then(|store| store.get(attachment.key.entity, attachment.key.script_type_id))
            .is_some_and(|entry| {
                entry.attachment_identity() == attachment.attachment_identity
                    && entry.slot().gc_handle == gc_handle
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
        match controls.last_mut() {
            Some(DispatchControlBatch::Lifecycle {
                control: previous,
                entries,
            }) if *previous == control => entries.push(entry),
            _ => controls.push(DispatchControlBatch::Lifecycle {
                control,
                entries: vec![entry],
            }),
        };
    }
    controls.push(DispatchControlBatch::Empty(ScriptDispatchControl::EndFrame));
    dispatch_controls(world, &controls);
    world.insert_resource(scratch);
}
