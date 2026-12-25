//! Managed script teardown fired when an entity is despawned.
//!
//! Every despawn -- immediate node/entity destroys, the deferred command-buffer
//! flush, recursive subtree despawns, and timer-delayed destroys ticked by the
//! ECS schedule -- flows through the single ECS choke point `World::despawn`,
//! which invokes registered despawn observers *before* the entity's storage is
//! removed. The scripting layer registers one such observer (see
//! `acacia_scripting_ffi::systems::install_script_teardown_observer`) that calls
//! [`fire_entity_script_teardown`]. This module is that observer's payload; it
//! does not know or care which despawn path triggered it.
//!
//! Teardown mirrors the per-script teardown performed by `acacia_script_detach`:
//! it sends `Disable` for an active lifecycle, then a destroy/release control
//! for every attached script. Managed dispatch invokes user callbacks only when
//! implemented, but always updates lifecycle state, cancels the instance,
//! unbinds it, and frees its `GCHandle`.
//!
//! A parallel UI-framework effort will emit its `Unmounted` event from an
//! analogous despawn observer — this is the managed-script instance of that
//! shared ECS mechanism.
//!
//! Teardown fires only the managed callbacks; the observer runs the packages'
//! detach hooks ([`run_entity_detach_hooks`]) and removes the entity's entries
//! from `ManagedScriptStore` afterward. It is a safe no-op in
//! pure-native worlds and when the entity has no managed script entries. A
//! detached script leaves no live entry to find, so detach followed by despawn
//! cannot dispatch teardown twice.

#[cfg(feature = "std")]
mod detach_hooks;
#[cfg(feature = "std")]
mod first_panic;
#[cfg(feature = "managed")]
mod lifecycle;
#[cfg(feature = "managed")]
mod references;
mod retirement;

#[cfg(feature = "std")]
pub use detach_hooks::{DetachHook, register_detach_hook, run_attachment_detach_hooks};
#[cfg(feature = "managed")]
pub use detach_hooks::{run_detach_hooks, run_entity_detach_hooks};
#[cfg(feature = "std")]
pub use first_panic::{PanicPayload, preserve_first_panic};
#[cfg(feature = "managed")]
pub use lifecycle::{
    EntityScriptTeardown, collect_entity_script_teardown, fire_entity_script_teardown, fire_script_teardown,
    fire_subtree_script_teardown,
};
#[cfg(feature = "managed")]
pub use references::{discard_all_reference_handles, drain_all_reference_handles, fire_entity_reference_teardown};
pub use retirement::{
    ScriptTeardownObserverInstalled, clear_retiring_entities, is_entity_retiring, is_script_attachment_retiring,
    is_script_entity_retiring, mark_entity_retiring, unmark_entity_retiring, with_script_attachment_retiring,
    with_script_entity_retiring,
};

#[cfg(all(test, feature = "managed"))]
#[path = "tests/script_teardown/mod.rs"]
mod tests;
