//! `ScriptCtx` world-surface tests, driven against a real `acacia-ecs` `World`.
//!
//! Each test builds a live world, registers real columns (both Rust *script
//! structs* as dynamic blob columns and genuine *engine* components), then
//! exercises the context surface end to end: component access through the name
//! seam, hierarchy queries, and the deferred structural commands (flushed at the
//! same point the managed C# packets are). The resource and event halves of the
//! name seam live in [`resources`] and [`events`].
//!
//! Note the surface has no `insert`/`remove`: runtime component-attach is
//! forbidden, so there is deliberately nothing to call - the absence is the
//! enforcement.
//!
//! [`scoped_borrows`] pins what the component surface hands back: a live column
//! guard, so an overlapping borrow is refused by the ECS's borrow cell rather
//! than aliasing the row.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use core::mem::ManuallyDrop;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::{
    Children, Component, ComponentTypeId, Disabled, DisabledByParent, Entity, Name, Parent, World,
    WorldAccess,
};
use acacia_scripting_core::script_commands;

use super::{ScriptCtx, ScriptSeams};
use crate::abi::{ScriptManifest, ScriptRecord, SCRIPT_ABI_REVISION};
use crate::lifecycle::NativeScriptStates;
use crate::registry::NativeScriptRegistry;
use crate::storage::register_script_components;
use crate::ScriptTypeId;

mod assets;
mod callback_context;
mod component_access;
mod drift;
mod events;
mod hierarchy;
mod instantiate;
mod lifecycle;
mod resources;
mod scoped_borrows;
mod violation_diagnostics;

// ---- Fixtures --------------------------------------------------------------

/// A Rust *script struct*: it is its own ECS component (dynamic blob column) and
/// carries the `Component` name seam, exactly like a `#[script]` type. Its
/// `Component::name()` is the two-segment `<crate>::<Ident>` the host registers
/// the column under - the same shape `#[script]` emits.
#[derive(Default, Clone, PartialEq, Debug)]
struct Health {
    hp: i32,
}
impl Component for Health {
    fn name() -> &'static str {
        "test_game::Health"
    }
}

#[derive(Default, Clone)]
struct EnginePosition {
    x: f32,
}
impl Component for EnginePosition {
    fn name() -> &'static str {
        "EnginePosition"
    }
}

// ---- Helpers ---------------------------------------------------------------

fn record<T: Default + Clone + Send + Sync + 'static>(name: &'static str) -> ScriptRecord {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    )
}

/// Register `T` as a dynamic script column named `name` (matching `T::name()`),
/// returning its host-issued component id.
fn register_script<T: Default + Clone + Send + Sync + 'static>(
    world: &mut World,
    name: &'static str,
) -> ComponentTypeId {
    let records = [record::<T>(name)];
    let manifest = ScriptManifest {
        abi_revision: SCRIPT_ABI_REVISION,
        record_count: records.len(),
        records: records.as_ptr(),
        data_record_count: 0,
        data_records: core::ptr::null(),
    };
    let mut registry = NativeScriptRegistry::new();
    // SAFETY: `records` outlives the call; every thunk and name pointer is valid.
    unsafe { registry.register_manifest(&manifest, None) }.expect("manifest registers");
    register_script_components(world, &mut registry).expect("columns register");
    registry
        .get(ScriptTypeId::from_name(name))
        .unwrap()
        .component_type_id()
        .unwrap()
}

/// Byte-move `value` into `entity`'s dynamic column `cid` (the same move-out the
/// engine performs), so a heap-owning field would be transferred, not copied.
fn attach_value<T>(world: &mut World, entity: Entity, cid: ComponentTypeId, value: T) {
    let value = ManuallyDrop::new(value);
    let ptr = (&*value as *const T).cast::<u8>();
    // SAFETY: `ptr` addresses `size_of::<T>()` bytes of a valid `T`;
    // `add_component_by_id` moves them into the byte column, which becomes the
    // owner. `value` is wrapped in `ManuallyDrop`, so the moved-out value is
    // not dropped here.
    unsafe {
        let bytes = core::slice::from_raw_parts(ptr, core::mem::size_of::<T>());
        world
            .add_component_by_id(entity, cid, bytes)
            .expect("insert must succeed");
    }
}

/// Register the trio `set_parent` / `set_active` touch, so hierarchy tests can
/// build real edges.
fn register_hierarchy(world: &mut World) {
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<DisabledByParent>("DisabledByParent");
}
