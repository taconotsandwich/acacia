//! Rust script types as dynamically-registered ECS blob-column components.
//!
//! The storage model is the one the user approved: **the script struct IS the
//! component.** Each registered Rust script type is registered as a dynamic ECS
//! component whose archetype blob column holds the struct value directly - the
//! struct's layout *is* the blob layout, with no header, weaving, or marshaling.
//! There is exactly one [`ComponentTypeId`] per script type, and no side store:
//! the column *is* the store, so despawn cleanup and prototype cloning fall out
//! of the column's own element lifecycle.
//!
//! # The component-identity landmine
//!
//! [`ComponentTypeId::of`] is backed by process-global statics (a `OnceLock` map
//! plus an atomic counter). A *plugin*-side copy of those statics would mint
//! ids that conflict with the host's, so plugin code must never run them. This
//! module keeps that rule: the **host** issues each script type's id through the
//! dynamic-id path ([`ComponentTypeId::next_dynamic`] - the same door the C#
//! managed-script campaign uses for its dynamic columns) and hands it to the
//! registry via [`NativeScriptRegistry::assign_component_type_id`]. The plugin
//! only ever receives ids as data; it never executes the
//! registry statics.
//!
//! # Element lifecycle = the ABI thunks
//!
//! A dynamic component in this engine carries a `drop_fn` and an optional
//! `clone_fn` (see `acacia_ecs`'s `ComponentInfo`). We wire both from the
//! script's [`ScriptRecord`](crate::abi::ScriptRecord) thunks:
//!
//! - **Drop.** The column's drop path runs the record's
//!   [`DropThunk`](crate::abi::DropThunk) on each element, so despawn (and any
//!   structural removal) tears each script instance down exactly once. No
//!   despawn observer, no bookkeeping - the column owns the teardown.
//! - **Clone.** Instantiating a prototype clones its components. A script struct
//!   may own heap data (a `String`/`Vec` field), so a bitwise column copy would
//!   alias - and then double-free - the source's allocation. Registering the
//!   record's [`CloneThunk`](crate::abi::CloneThunk) as the column's `clone_fn`
//!   makes the engine's `clone_entity_recursive` deep-copy each script column
//!   instead, so `instantiate(prototype)` "just works".
//!
//! The one impedance mismatch is ABI shape: the record thunks are
//! `extern "C" fn(*.. c_void)` (they cross the plugin/dylib boundary), while the
//! ECS glue slots are the Rust-ABI `unsafe fn(*.. u8)`. [`ecs_drop_glue`] /
//! [`ecs_clone_glue`] bridge that in the single, documented place below.
//!
//! (Aside: the shipped **C#** design differs here - it keeps managed script
//! state in a resource *side store* and clones it with a clone observer, not in
//! dynamic columns. The Rust design deliberately uses real blob columns because
//! the ECS surface (`register_by_id` + `clone_fn`) is built for exactly this and
//! it removes the side store entirely.)

use std::alloc::{Layout, LayoutError};

use acacia_ecs::{ComponentTypeId, World};

use crate::abi::{CloneThunk, DropThunk};
use crate::registry::NativeScriptRegistry;
use crate::ScriptTypeId;

/// Why [`register_script_components`] could not register a script's column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptStorageError {
    /// A script's recorded `size`/`align` do not form a valid [`Layout`]. The
    /// derive macro sources these from `size_of`/`align_of`, so this only fires
    /// for a corrupt or hostile manifest that slipped past registration.
    InvalidLayout {
        /// The offending script's name.
        script: String,
        /// The recorded element size.
        size: usize,
        /// The recorded element alignment.
        align: usize,
    },
}

impl std::fmt::Display for ScriptStorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLayout {
                script,
                size,
                align,
            } => write!(
                f,
                "script `{script}` has an invalid blob layout (size={size}, align={align})"
            ),
        }
    }
}

impl std::error::Error for ScriptStorageError {}

/// Register every not-yet-stored script type in `registry` as a dynamic ECS
/// component whose blob column stores the struct directly.
///
/// For each entry that still lacks a component id, this mints a fresh id via
/// [`ComponentTypeId::next_dynamic`], registers a dynamic component of the
/// script's `size`/`align` with the record's drop and clone thunks as the
/// column's `drop_fn`/`clone_fn`, and records the id back into the entry via
/// [`NativeScriptRegistry::assign_component_type_id`]. Returns the number of new
/// columns registered.
///
/// The pass is **idempotent**: entries that already carry a component id (e.g.
/// from a prior call, or a second plugin's registration pass) are skipped, so a
/// script type never gets two columns. Errors are all-or-nothing per entry: an
/// entry is only skipped or fully registered, and a layout failure returns
/// before touching the world so no half-registered column is left behind.
pub fn register_script_components(
    world: &mut World,
    registry: &mut NativeScriptRegistry,
) -> Result<usize, ScriptStorageError> {
    // Stage the work while borrowing `registry` immutably (validating layouts up
    // front), then mint ids and mutate both world and registry with the borrow
    // released. This also keeps the whole pass all-or-nothing on a bad layout.
    let mut pending: Vec<Pending> = Vec::new();
    for entry in registry.iter() {
        if entry.component_type_id().is_some() {
            continue;
        }
        let layout =
            Layout::from_size_align(entry.size(), entry.align()).map_err(|_: LayoutError| {
                ScriptStorageError::InvalidLayout {
                    script: entry.name().as_str().to_owned(),
                    size: entry.size(),
                    align: entry.align(),
                }
            })?;
        pending.push(Pending {
            script: entry.type_id(),
            name: entry.name().as_str().to_owned(),
            layout,
            drop: entry.drop_in_place(),
            clone: entry.clone_thunk(),
        });
    }

    let registered = pending.len();
    for item in pending {
        // The host owns id issuance; plugin code never runs the id statics.
        let id = ComponentTypeId::next_dynamic();

        // `register_by_id` needs a `&'static str`. The registered set of script
        // types is bounded and lives for the process, so leaking each name once
        // is the honest way to satisfy that (no per-frame allocation).
        let name: &'static str = Box::leak(item.name.into_boxed_str());

        // SAFETY: native script manifests enter the registry only through the
        // unsafe manifest boundary, which guarantees each represented script
        // type is Send + Sync + 'static and its layout and glue are valid for
        // every column lifetime.
        unsafe {
            world.component_registry_mut().register_by_id(
                id,
                item.layout,
                Some(ecs_drop_glue(item.drop)),
                Some(ecs_clone_glue(item.clone)),
                name,
            );
        }

        // The id was just minted for a type we read out of this very registry,
        // so the assignment cannot miss.
        registry
            .assign_component_type_id(item.script, id)
            .expect("script type was iterated from this registry");
    }

    Ok(registered)
}

/// One staged registration: everything needed to register a column, captured
/// while the registry borrow is still live.
struct Pending {
    script: ScriptTypeId,
    name: String,
    layout: Layout,
    drop: DropThunk,
    clone: CloneThunk,
}

/// Bridge a record [`DropThunk`] into the ECS column `drop_fn` slot.
///
/// The ECS glue slot is the Rust-ABI `unsafe fn(*mut u8)`; the record thunk is
/// `unsafe extern "C" fn(*mut c_void)` because it crosses the plugin boundary.
fn ecs_drop_glue(thunk: DropThunk) -> unsafe fn(*mut u8) {
    // SAFETY: both are single-pointer-argument, no-return function pointers, so
    // the transmute preserves representation (all fn pointers are one code
    // address). `*mut c_void` and `*mut u8` are the same thin-pointer
    // representation, and the C and Rust ABIs lower a single pointer argument
    // with no return value identically on every target the engine builds for, so
    // calling the result through the Rust-ABI pointer invokes the extern "C"
    // thunk correctly. The pointee contract - a live, `T`-laid-out blob element -
    // is exactly what the column upholds when it runs its `drop_fn`.
    unsafe { std::mem::transmute::<DropThunk, unsafe fn(*mut u8)>(thunk) }
}

/// Bridge a record [`CloneThunk`] into the ECS column `clone_fn` slot.
///
/// See [`ecs_drop_glue`] for the ABI-bridge invariant; here the thunk is
/// `unsafe extern "C" fn(*const c_void, *mut c_void)` and the slot is
/// `unsafe fn(*const u8, *mut u8)`.
fn ecs_clone_glue(thunk: CloneThunk) -> unsafe fn(*const u8, *mut u8) {
    // SAFETY: as in `ecs_drop_glue`, but with a two-pointer, no-return signature.
    // The source points to a live `T`; the destination to uninitialized,
    // correctly-sized/aligned storage the column just reserved - exactly the
    // clone thunk's contract.
    unsafe { std::mem::transmute::<CloneThunk, unsafe fn(*const u8, *mut u8)>(thunk) }
}

#[cfg(test)]
mod tests;
