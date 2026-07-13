//! ECS clone observer that re-shells managed scripts on cloned entities.
//!
//! Entity cloning copies component storage. For the script components this is
//! made sound in two layers:
//!
//! * `ScriptSlot` is registered with clone glue that *neutralizes* the copy --
//!   the managed `gc_handle` is zeroed so the clone never aliases the source's
//!   live C# instance (see [`ScriptSlot::clone_into_ptr`]).
//! * `ScriptFieldBlob` is plain-old-data (a correct byte copy) and
//!   `DynamicScriptFields` is deep-cloned, so the clone owns independent,
//!   equal-valued field storage.
//!
//! A neutralized slot is inert (a zero handle is skipped by dispatch and
//! teardown), but it is not yet a *working* script: the clone needs its own
//! managed instance. This observer performs that hand-off without inventing a
//! parallel instantiation path. It converts each cloned script back into a
//! `PendingScriptFields` entry -- exactly the staging component the node loader
//! stamps -- and drops the neutralized slot. The runtime's existing
//! `attach_pending_managed_scripts` pass then instantiates a fresh managed shell
//! for each pending script and routes it through the normal attach machinery
//! (Awake/OnEnable after native field storage is installed), identical to a
//! node-loaded script.
//!
//! Registered once per world by [`ScriptingPlugin`], mirroring the teardown
//! observer.
//!
//! [`ScriptSlot::clone_into_ptr`]: acacia_scripting_core::script_slot::ScriptSlot::clone_into_ptr
//! [`ScriptingPlugin`]: crate::ScriptingPlugin

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicScriptFields, PendingScriptFields, ScriptReferenceTable};

/// Register the script-reshell clone observer on `world`.
///
/// Idempotent per world in practice: the plugin (and each lifecycle-enabled test
/// world) calls this exactly once at setup, alongside the teardown observer.
pub fn install_script_clone_observer(world: &mut World) {
    world.register_clone_observer(reshell_cloned_scripts);
}

/// For every script the clone inherited, replace its neutralized slot with a
/// pending-attach entry so the runtime attach pass gives it a fresh managed
/// shell. See the module docs for the full rationale.
fn reshell_cloned_scripts(world: &mut World, _source: Entity, cloned: Entity) {
    if let Some(table) = world.get_component_mut::<ScriptReferenceTable>(cloned) {
        table
            .bind_entity(cloned)
            .expect("cloned script reference table must bind to its cloned entity");
    }

    // Gather the registered script component set up front so the ScriptTypeMap
    // borrow is released before we touch component storage. Absent map =>
    // no managed runtime, nothing to do.
    let script_components: Vec<(ComponentTypeId, ScriptTypeId)> =
        match world.get_resource::<ScriptTypeMap>() {
            Some(stm) => stm.iter_script_components().copied().collect(),
            None => return,
        };
    if script_components.is_empty() {
        return;
    }

    // Slot-derived entries are staged here, then merged into the clone's
    // `PendingScriptFields` below. The source *may* carry both live
    // `ScriptSlot`s and a `PendingScriptFields` (the raw FFI attach path does
    // not consume pending fields), in which case the clone already holds a
    // deep-cloned map -- see the merge at the tail.
    let mut pending = PendingScriptFields::default();

    for (comp_id, tid) in script_components {
        // Read the neutralized slot the clone glue produced for this script
        // type, if the clone actually carries it.
        let slot = {
            let Some(ptr) = (unsafe { world.get_component_ptr_mut_by_id(cloned, comp_id) }) else {
                continue;
            };
            unsafe { *(ptr as *const ScriptSlot) }
        };
        // The clone glue must have zeroed the handle; the clone must never alias
        // the source's managed instance.
        debug_assert_eq!(
            slot.gc_handle, 0,
            "cloned ScriptSlot must be neutralized by clone glue"
        );
        let enabled = slot.is_enabled();

        let (type_name, field_blob_comp_id, field_blob_size) = {
            let stm = world.resource::<ScriptTypeMap>();
            (
                stm.type_name(tid).map(str::to_owned),
                stm.field_blob_component_id(tid),
                stm.field_blob_size(tid),
            )
        };
        let Some(type_name) = type_name else {
            continue;
        };

        // Drop the handle-less placeholder slot: the fresh managed shell created
        // by the attach pass installs its own slot.
        let _ = world.remove_component_by_id(cloned, comp_id);
        super::index::remove_indexed_script(world, cloned, comp_id);

        if enabled {
            // Stage the clone's already-deep-copied field values as pending
            // fields. Raw blob bytes are consumed verbatim by
            // pending-field resolution (their length matches `field_blob_size`), so
            // fixed-field values round-trip losslessly with no field-map
            // dependency, and the deep-copied `DynamicScriptFields` component is
            // left in place and preserved (hydrate is a no-op on non-TOML bytes).
            let blob = match field_blob_comp_id {
                Some(blob_cid) if field_blob_size > 0 => {
                    let mut buf = vec![0u8; field_blob_size];
                    let copied = unsafe {
                        world.get_component_bytes_by_id(
                            cloned,
                            blob_cid,
                            buf.as_mut_ptr(),
                            buf.len(),
                        )
                    };
                    if copied == Some(field_blob_size) {
                        buf
                    } else {
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            };
            pending.insert_materialized(type_name, blob);
        } else {
            // A disabled authored script gets no managed instance at node load;
            // a disabled clone matches that by carrying no script for this type
            // at all. Drop the orphaned field storage so the clone is, for this
            // script type, byte-for-byte a never-attached entity.
            if let Some(blob_cid) = field_blob_comp_id {
                let _ = world.remove_component_by_id(cloned, blob_cid);
            }
            let remove_dynamic_component =
                if let Some(dynamic) = world.get_component_mut::<DynamicScriptFields>(cloned) {
                    dynamic.remove_script(tid.0);
                    dynamic.is_empty()
                } else {
                    false
                };
            if remove_dynamic_component {
                let _ = world.remove_component::<DynamicScriptFields>(cloned);
            }
        }
    }

    if !pending.scripts.is_empty() {
        PendingScriptFields::register(world);
        // The clone already carries a deep-cloned `PendingScriptFields` when the
        // source held authored-but-unattached fields alongside its live slots
        // (the raw FFI attach path does not consume pending). Merge the
        // slot-derived entries INTO that map rather than overwriting it, so
        // authored fields for *other* script types survive the clone. On a
        // per-script-type collision the slot-derived entry wins: it reflects the
        // live script's current field-blob state, and keeping both would make
        // the attach pass build two managed shells for one script.
        if let Some(existing) = world.get_component_mut::<PendingScriptFields>(cloned) {
            for (type_name, blob) in pending.scripts {
                existing.insert_materialized(type_name, blob);
            }
        } else {
            world.add_component(cloned, pending);
        }
    }
}
