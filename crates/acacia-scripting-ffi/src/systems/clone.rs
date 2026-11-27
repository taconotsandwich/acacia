//! ECS clone observer that re-shells managed scripts on cloned entities.
//!
//! Script state lives outside archetypes in `ManagedScriptStore`, so this
//! observer explicitly deep-clones the source entries. Handles are neutralized
//! to prevent the clone from aliasing a live managed instance, while fixed and
//! dynamic fields remain independent copies. Scripts are staged through
//! `PendingScriptFields`; the normal attach pass then adopts the neutralized
//! storage and creates a fresh managed shell while preserving enabled state.
//!
//! Registered once per world by [`ScriptingPlugin`], mirroring the teardown
//! observer.
//!
//! [`ScriptingPlugin`]: crate::ScriptingPlugin

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::ManagedScriptStore,
};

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
fn reshell_cloned_scripts(world: &mut World, source: Entity, cloned: Entity) {
    if let Some(table) = world.get_component_mut::<ScriptReferenceTable>(cloned) {
        table
            .bind_entity(cloned)
            .expect("cloned script reference table must bind to its cloned entity");
    }

    let cloned_scripts = match world.get_resource_mut::<ManagedScriptStore>() {
        Some(store) => store.clone_entity_storage(source, cloned),
        None => return,
    };
    if cloned_scripts.is_empty() {
        return;
    }

    // Store-derived entries are staged here, then merged into the clone's
    // `PendingScriptFields` below. The source *may* carry both live
    // managed entries and a `PendingScriptFields` (the raw FFI attach path does
    // not consume pending fields), in which case the clone already holds a
    // deep-cloned map -- see the merge at the tail.
    let mut pending = PendingScriptFields::default();

    for cloned_script in cloned_scripts {
        let tid = cloned_script.script_type_id;
        let type_name = world
            .get_resource::<ScriptTypeMap>()
            .and_then(|types| types.type_name(tid).map(str::to_owned));
        let Some(type_name) = type_name else {
            continue;
        };
        remove_cloned_pending_script(world, cloned, tid, Some(&type_name));
        pending.insert_materialized_with_enabled(
            type_name,
            cloned_script.fixed_fields,
            acacia_scripting_core::managed_component::is_enabled(world, cloned, tid),
        );
    }

    if !pending.scripts.is_empty() {
        PendingScriptFields::register(world);
        // The clone already carries a deep-cloned `PendingScriptFields` when the
        // source held authored-but-unattached fields alongside its live slots
        // (the raw FFI attach path does not consume pending). Merge the
        // store-derived entries INTO that map rather than overwriting it, so
        // authored fields for *other* script types survive the clone. On a
        // per-script-type collision the store-derived entry wins: it reflects the
        // live script's current field-blob state, and keeping both would make
        // the attach pass build two managed shells for one script.
        if let Some(existing) = world.get_component_mut::<PendingScriptFields>(cloned) {
            for (type_name, blob) in &pending.scripts {
                let enabled = pending.is_enabled(type_name).unwrap_or(true);
                existing.insert_materialized_with_enabled(type_name.clone(), blob.clone(), enabled);
            }
        } else {
            world.add_component(cloned, pending);
        }
    }
}

fn remove_cloned_pending_script(
    world: &mut World,
    cloned: Entity,
    script_type_id: acacia_scripting_core::ScriptTypeId,
    type_name: Option<&str>,
) {
    let names = world
        .get_component::<PendingScriptFields>(cloned)
        .map(|pending| {
            let field_map =
                world.get_resource::<acacia_script_fields::field_map::FieldMapResource>();
            pending
                .scripts
                .keys()
                .filter(|name| {
                    let authored_type_id = xxhash_rust::xxh64::xxh64(name.as_bytes(), 0);
                    type_name.is_some_and(|type_name| {
                        name.as_str() == type_name
                            || name.as_str() == type_name.rsplit('.').next().unwrap_or(type_name)
                    }) || authored_type_id == script_type_id.0
                        || field_map
                            .as_deref()
                            .and_then(|field_map| field_map.get_by_id(authored_type_id))
                            .is_some_and(|entry| entry.type_id == script_type_id.0)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let remove_component = world
        .get_component_mut::<PendingScriptFields>(cloned)
        .is_some_and(|pending| {
            for name in names {
                pending.remove(&name);
            }
            pending.is_empty()
        });
    if remove_component {
        world.remove_component::<PendingScriptFields>(cloned);
    }
}
