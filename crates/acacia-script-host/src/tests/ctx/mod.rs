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
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::{
    ActivityPolicy, Children, Component, ComponentTypeId, Disabled, Entity, Name, Parent, World, WorldAccess,
};
use acacia_scripting_core::script_commands;

use super::{ScriptCtx, ScriptSeams};
use crate::lifecycle::NativeScriptStates;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::ScriptRecord;
use crate::storage::register_script_components;
use acacia_scripting_core::ScriptTypeId;

mod application;
mod assets;
mod callback_context;
mod component_access;
mod drift;
mod events;
mod hierarchy;
mod instantiate;
mod lifecycle;
mod persistence;
mod project_settings;
mod resources;
mod scoped_borrows;
mod violation_diagnostics;
mod world;

// ---- Fixtures --------------------------------------------------------------

/// A Rust *script struct*: it is its own ECS component (dynamic blob column) and
/// carries the `Component` name seam, exactly like a `#[script]` type. Its
/// `Component::name()` is the two-segment `<crate>::<Ident>` the host registers
/// the column under - the same shape `#[script]` emits.
#[derive(Default, Clone, PartialEq, Debug, Component)]
#[component(name = "test_game::Health", enableable)]
struct Health {
    hp: i32,
}

#[derive(Default, Clone, Component)]
#[component(enableable)]
struct EnginePosition {
    x: f32,
}

// ---- Helpers ---------------------------------------------------------------

fn record<T: Default + Clone + Send + Sync + 'static>(name: &'static str) -> ScriptRecord {
    use crate::{export::EMPTY_FIELDS, export::access_list, export::deserialize_thunk, export::make_record};
    make_record::<T>(
        name,
        deserialize_thunk::<T>,
        [None; 14],
        [access_list(&[]); 5],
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
    let mut registry = NativeScriptRegistry::new();
    registry.register_records(&records, None).expect("records register");
    register_script_components(world, &mut registry).expect("columns register");
    registry
        .get(ScriptTypeId::from_name(name))
        .unwrap()
        .component_type_id()
        .unwrap()
}

fn attach_value<T: Send + Sync + 'static>(world: &mut World, entity: Entity, cid: ComponentTypeId, value: T) {
    world
        .add_boxed_component_by_id(entity, cid, Box::new(value))
        .expect("insert must succeed");
}

/// Register the trio `reparent` / `set_active` touch, so hierarchy tests can
/// build real edges.
fn register_hierarchy(world: &mut World) {
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
}
