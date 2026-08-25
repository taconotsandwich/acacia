//! The native Rust-script attach router.
//!
//! This is the world-exclusive pass that turns *authored* Rust scripts into live
//! ECS state. It scans every entity's
//! [`PendingScriptFields`](acacia_scripting_core::PendingScriptFields) - the map
//! the node loader stages per entity - and, for each script name registered in
//! the host [`NativeScriptRegistry`], it:
//!
//! 1. **Default-constructs** the script into a scratch buffer (the record's
//!    construct thunk),
//! 2. **Deserializes** the authored `#[field]` values onto it (the record's
//!    deserialize thunk) - so the instance is *fully initialized before it ever
//!    enters its column*,
//! 3. **Inserts** the initialized bytes into the entity's script blob column
//!    (byte-move, the column takes ownership),
//! 4. **Consumes** the name from `PendingScriptFields` - the router is
//!    *single-owner*, so the managed (C#) pass never sees a name a native script
//!    claimed,
//! 5. **Seeds the instance's lifecycle bookkeeping** from the authored `enabled`
//!    flag ([`crate::lifecycle`]) - *before* any callback runs, so a callback
//!    that toggles its own instance writes into a live entry,
//! 6. **Fires the attach-time callbacks** - `Awake` then `OnEnable`, in that
//!    order, gated exactly as the managed attach gates them (see
//!    [`run_attach_callbacks`]).
//!
//! Names **not** in the native registry (C# scripts, or unknown names) are left
//! untouched in `PendingScriptFields` for the managed pass.
//!
//! # Scheduling
//!
//! [`attach_pending_native_scripts`] is the testable core: hand it a world and a
//! registry and it runs one pass. The runtime's shared end-of-frame script
//! router invokes the native pass before the managed pass, then rejects any
//! authored script fields neither selected host consumed.
//!
//! # SAFETY: the move-out attach pattern
//!
//! Steps 1-3 mirror the engine's own type-erased attach: a `T`-sized, `T`-aligned
//! scratch buffer is default-constructed in place, the authored fields are
//! applied, and then the bytes are *moved* into the column (which becomes their
//! owner). The scratch is afterwards freed as raw bytes - never dropped as `T` -
//! so a heap-owning field (a `String`/`Vec`) is moved, not double-freed. If
//! deserialization fails, the constructed instance *is* dropped as `T` (freeing
//! any heap its `Default` allocated) and nothing is inserted.

use ::alloc::alloc as raw_alloc;
use ::alloc::string::String;
use ::alloc::vec::Vec;
use core::alloc::Layout;

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::{
    script_commands, PendingScriptFields, ScriptTypeId, PENDING_SCRIPT_FIELDS_COMPONENT_NAME,
};

use crate::abi::DeserializeStatus;
use crate::ctx::ScriptSeams;
use crate::invoke::{invoke_callback, DeferredScope, FrameTiming};
use crate::lifecycle;
use crate::mask::Callback;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};

/// The outcome of one native attach pass.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NativeAttachReport {
    /// How many native script instances were initialized and attached.
    pub attached: usize,
    /// Per-script failures (deserialization errors, or missing columns).
    pub failures: Vec<NativeAttachFailure>,
}

impl NativeAttachReport {
    /// Number of failures recorded.
    pub fn failed(&self) -> usize {
        self.failures.len()
    }

    /// Whether the pass attached nothing and hit no failures.
    pub fn is_empty(&self) -> bool {
        self.attached == 0 && self.failures.is_empty()
    }
}

/// One native attach that did not complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeAttachFailure {
    /// The entity whose script failed to attach.
    pub entity: Entity,
    /// The authored script name.
    pub script: String,
    /// Why it failed.
    pub error: NativeAttachError,
}

/// Why a native attach failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeAttachError {
    /// The deserialize thunk rejected the authored payload with this status. The
    /// name is consumed (single-owner) and no instance is attached.
    Deserialize(DeserializeStatus),
    /// The script is registered but its blob column is not (the storage pass
    /// must run before attach). The name is *left pending* so a later pass, once
    /// the column exists, can attach it. Unreachable when boot orders the passes
    /// correctly; recorded rather than panicked so a mis-ordering is visible.
    ColumnNotRegistered,
}

/// A native script staged for attach, captured while the world was borrowed
/// immutably so the mutating second phase owns all its inputs.
struct Staged {
    entity: Entity,
    name: String,
    id: ScriptTypeId,
    blob: Vec<u8>,
    enabled: bool,
}

/// Run one native attach pass over `world`, attaching every authored Rust script
/// whose name is in `registry` and consuming it from `PendingScriptFields`.
///
/// See the [module docs](self) for the full contract. This is a pure function of
/// `(world, registry)` so it can be driven directly in tests; the scheduled
/// wrapper supplies the registry from a world resource.
pub fn attach_pending_native_scripts(
    world: &mut World,
    registry: &NativeScriptRegistry,
) -> NativeAttachReport {
    let mut report = NativeAttachReport::default();

    let Some(pending_id) = pending_fields_column(world) else {
        // No `PendingScriptFields` column registered: nothing was ever staged.
        return report;
    };

    // Phase 1: collect every native-registered name under a shared world borrow.
    let mut staged = collect_native(world, pending_id, registry);
    if staged.is_empty() {
        return report;
    }
    // Deterministic attach order (HashMap iteration is not): by entity, then name.
    staged.sort_by(|a, b| {
        a.entity
            .index()
            .cmp(&b.entity.index())
            .then_with(|| a.name.cmp(&b.name))
    });

    // Attach-time callbacks need a context; build the timing and a fresh resolver
    // once for the whole pass.
    let timing = FrameTiming::read(world);
    let seams = registry.seams();
    let world_ptr = world as *mut World;
    let owns_deferred_scope = !script_commands::is_deferred_for(world_ptr);
    // SAFETY: `world` remains live and exclusive through the attach pass.
    let deferred_scope = unsafe { DeferredScope::enter_raw(world_ptr) };

    // Phase 2: initialize, insert, consume, and fire callbacks - mutating world.
    for item in staged {
        let Some(entry) = registry.get(item.id) else {
            // `contains` was true in phase 1; a registry is never mutated mid-pass.
            continue;
        };
        let Some(cid) = entry.component_type_id() else {
            report.failures.push(NativeAttachFailure {
                entity: item.entity,
                script: item.name,
                error: NativeAttachError::ColumnNotRegistered,
            });
            continue; // leave the name pending (retriable)
        };

        // SAFETY: `cid` is the column registered for this script type, of the
        // record's own size/align; the entry's thunks are the real ABI thunks.
        match unsafe { init_and_insert(world, item.entity, cid, entry, &item.blob) } {
            InitOutcome::Attached => {
                consume_name(world, item.entity, pending_id, &item.name);
                // Seed the lifecycle bookkeeping *before* the attach callbacks, so
                // a callback's own `set_script_enabled` writes into a live entry
                // that a later seed cannot clobber.
                lifecycle::states_mut(world).seed_attached(item.entity, cid, item.enabled);
                run_attach_callbacks(world, &seams, item.entity, cid, entry, timing);
                report.attached += 1;
            }
            InitOutcome::Failed(status) => {
                // Single-owner: this native name is claimed even on failure, so
                // the managed pass never re-attempts it. Report it instead.
                consume_name(world, item.entity, pending_id, &item.name);
                report.failures.push(NativeAttachFailure {
                    entity: item.entity,
                    script: item.name,
                    error: NativeAttachError::Deserialize(status),
                });
            }
        }
    }

    deferred_scope.commit();
    if owns_deferred_scope {
        script_commands::flush_core_commands(world);
    }

    report
}

/// Resolve the `PendingScriptFields` column id by the name it is registered
/// under - never `ComponentTypeId::of` (this crate is also linked into plugins;
/// see [`crate::ctx`]).
fn pending_fields_column(world: &World) -> Option<ComponentTypeId> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == PENDING_SCRIPT_FIELDS_COMPONENT_NAME)
        .map(|info| info.type_id)
}

/// Collect every pending script name that the native registry knows, cloning the
/// blob and reading the authored-enabled flag, under a shared world borrow.
fn collect_native(
    world: &World,
    pending_id: ComponentTypeId,
    registry: &NativeScriptRegistry,
) -> Vec<Staged> {
    let mut staged = Vec::new();
    for entity in world.all_entities() {
        let Some(ptr) = world.get_component_ptr_by_id(entity, pending_id) else {
            continue;
        };
        // SAFETY: the column resolved by name stores `PendingScriptFields`; `ptr`
        // addresses a live element and stays valid for this shared borrow.
        let pending = unsafe { &*ptr.cast::<PendingScriptFields>() };
        for (name, blob) in &pending.scripts {
            let id = ScriptTypeId::from_name(name);
            if !registry.contains(id) {
                continue; // C#-only or unknown: pass through untouched.
            }
            staged.push(Staged {
                entity,
                name: name.clone(),
                id,
                blob: blob.clone(),
                enabled: pending.is_enabled(name).unwrap_or(true),
            });
        }
    }
    staged
}

/// The result of constructing + deserializing one instance.
enum InitOutcome {
    /// The instance was initialized and moved into its column.
    Attached,
    /// Deserialization rejected the payload; nothing was inserted.
    Failed(DeserializeStatus),
}

/// Default-construct the script, apply its authored fields, and - on success -
/// move it into `entity`'s column `cid`.
///
/// # Safety
///
/// `cid` must be the column registered for `entry`'s script type (same
/// size/align), and `entry`'s thunks must be the real ABI thunks for that type.
unsafe fn init_and_insert(
    world: &mut World,
    entity: Entity,
    cid: ComponentTypeId,
    entry: &ScriptTypeEntry,
    blob: &[u8],
) -> InitOutcome {
    let size = entry.size();
    // Allocate `size.max(align)` bytes (always non-zero, since `align >= 1`), not
    // `size`: a zero-sized script must still get a *real*, non-dangling address.
    // The world's move-in alias guard reduces, for a ZST, to "source pointer ==
    // the column's dangling base (`align`)"; a genuine allocation is distinct
    // from that sentinel, so the insert is not mistaken for a self-overwrite once
    // the shared ZST column already holds another instance. A `size`-byte scratch
    // is a subset of this buffer, so every thunk writes within bounds.
    let scratch_size = size.max(entry.align());
    let layout = Layout::from_size_align(scratch_size, entry.align())
        .expect("script layout was validated at registration");

    // SAFETY: `layout` has a non-zero size (`align >= 1`).
    let buf = unsafe { raw_alloc::alloc(layout) };
    if buf.is_null() {
        raw_alloc::handle_alloc_error(layout);
    }

    // SAFETY: `buf` is `size`-byte, `align`-aligned storage for the script type
    // (the allocation is at least `size` bytes). The construct thunk initializes
    // it to `T::default()`; the deserialize thunk then reads `blob` and assigns
    // the authored `#[field]`s.
    let status = unsafe {
        (entry.construct())(buf.cast());
        (entry.deserialize())(buf.cast(), blob.as_ptr(), blob.len())
    };

    if status.is_ok() {
        // SAFETY: `buf` holds a fully initialized instance for `size` bytes.
        unsafe {
            let bytes = core::slice::from_raw_parts(buf, size);
            world
                .add_component_by_id(entity, cid, bytes)
                .expect("native script column insert must succeed");
            // The instance was moved out; free only the raw scratch bytes.
            raw_alloc::dealloc(buf, layout);
        }
        InitOutcome::Attached
    } else {
        // SAFETY: `buf` holds a live, initialized instance; drop it as the script
        // type (freeing any heap its `Default` owns), then free the scratch.
        unsafe {
            (entry.drop_in_place())(buf.cast());
            raw_alloc::dealloc(buf, layout);
        }
        InitOutcome::Failed(status)
    }
}

/// Remove `name` from the entity's `PendingScriptFields` (single-owner consume).
fn consume_name(world: &mut World, entity: Entity, pending_id: ComponentTypeId, name: &str) {
    let remove_component = if let Some(ptr) = world.component_ptr_mut_by_id(entity, pending_id) {
        // SAFETY: `pending_id`'s column stores `PendingScriptFields`; `entity` is the
        // one just iterated/attached, alive here, and uniquely borrowed via `&mut`.
        let pending = unsafe { &mut *ptr.cast::<PendingScriptFields>() };
        pending.remove(name);
        pending.is_empty()
    } else {
        false
    };
    if remove_component {
        world
            .remove_component_by_id(entity, pending_id)
            .expect("pending script field component removal must succeed");
    }
}

/// Fire the attach-time callbacks, mirroring the managed attach gating exactly,
/// and record the instance's resulting `lifecycle_active` bit.
///
/// The caller has already seeded the instance's lifecycle entry from the authored
/// `enabled` flag, so this reads that entry rather than taking the flag as an
/// argument - which is what makes the ordering below meaningful:
///
/// - **`Awake`** runs iff the script implements it (the thunk's presence *is* the
///   mask - the two are validated consistent at registration). It is *not* gated
///   by enabled/active, matching the managed `call_awake = mask.has(Awake)`.
/// - The enabled bit is then re-read, **after** `Awake`: a script that disables
///   itself in its own `Awake` suppresses its attach-time `OnEnable`, the managed
///   behaviour.
/// - **`OnEnable`** runs iff the script implements it **and** the instance is
///   still enabled **and** the entity is active in the hierarchy - matching the
///   managed `lifecycle_active = is_enabled() && is_active_in_hierarchy()`.
/// - That same `enabled && is_active_in_hierarchy` is finally recorded as the
///   instance's `lifecycle_active`, so teardown's `OnDisable` pairs with this
///   `OnEnable` and the update pass's transition sub-pass has a baseline to diff
///   against.
///
/// Both callbacks run *after* full deserialization, so a callback that reads its
/// own `#[field]` sees the authored value, not the default. Every invocation goes
/// through [`invoke_callback`], so a panicking attach callback is caught and
/// logged rather than aborting the pass (the same policy the runners use).
fn run_attach_callbacks(
    world: &mut World,
    seams: &ScriptSeams,
    entity: Entity,
    cid: ComponentTypeId,
    entry: &ScriptTypeEntry,
    timing: FrameTiming,
) {
    if let Some(thunk) = entry.callback(Callback::Awake) {
        invoke_callback(
            world,
            seams,
            entity,
            cid,
            thunk,
            timing,
            entry.name().as_str(),
            Callback::Awake,
        );
    }
    let enabled = lifecycle::states_mut(world).is_enabled(entity, cid);
    let lifecycle_active = enabled && world.is_active_in_hierarchy(entity);
    if lifecycle_active {
        if let Some(thunk) = entry.callback(Callback::OnEnable) {
            invoke_callback(
                world,
                seams,
                entity,
                cid,
                thunk,
                timing,
                entry.name().as_str(),
                Callback::OnEnable,
            );
        }
    }
    lifecycle::states_mut(world).set_lifecycle_active(entity, cid, lifecycle_active);
}

#[cfg(test)]
#[path = "tests/attach/mod.rs"]
mod tests;
