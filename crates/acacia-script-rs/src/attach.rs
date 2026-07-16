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
//! 5. **Fires the attach-time callbacks** - `Awake` then `OnEnable`, in that
//!    order, gated exactly as the managed attach gates them (see
//!    [`run_attach_callbacks`]).
//!
//! Names **not** in the native registry (C# scripts, or unknown names) are left
//! untouched in `PendingScriptFields` for the managed pass.
//!
//! # Scheduling
//!
//! [`attach_pending_native_scripts`] is the testable core: hand it a world and a
//! registry and it runs one pass. Where it runs in the frame - and how the
//! registry is threaded in - is fixed by [`crate::schedule`] and installed by
//! the boot wiring (commit 8): a world-exclusive system at
//! [`Phase::EarlyUpdate`](crate::schedule::NATIVE_SCRIPT_ATTACH_PHASE), strictly
//! before the managed attach pass.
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

use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::{
    PendingScriptFields, ScriptTypeId, PENDING_SCRIPT_FIELDS_COMPONENT_NAME,
};

use crate::abi::{CallbackThunk, DeserializeStatus};
use crate::ctx::{ComponentIds, ScriptCtx};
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
/// wrapper that supplies the registry from a world resource is commit 8's.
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
    let (delta_time, fixed_delta_time, elapsed) = frame_time(world);
    let ids = ComponentIds::new();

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
                run_attach_callbacks(
                    world,
                    &ids,
                    item.entity,
                    cid,
                    entry,
                    item.enabled,
                    delta_time,
                    fixed_delta_time,
                    elapsed,
                );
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

/// Read the current frame timing from the world's [`TimeResource`], or zeros if
/// it is absent (e.g. a bare test world).
fn frame_time(world: &World) -> (f32, f32, f64) {
    match world.get_resource::<TimeResource>() {
        Some(time) => (time.delta_time, time.fixed_delta_time, time.elapsed),
        None => (0.0, 0.0, 0.0),
    }
}

/// Collect every pending script name that the native registry knows, cloning the
/// blob and reading the authored-enabled flag, under a shared world borrow.
fn collect_native(
    world: &World,
    pending_id: ComponentTypeId,
    registry: &NativeScriptRegistry,
) -> Vec<Staged> {
    let mut staged = Vec::new();
    for (entity, ptr) in world.iter_component_by_id(pending_id) {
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
    let buf = unsafe { alloc(layout) };
    if buf.is_null() {
        handle_alloc_error(layout);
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
        // SAFETY: `buf` holds a fully-initialized instance of the column's type;
        // `add_component_by_id` byte-moves `size` bytes in and takes ownership
        // (`size` equals the registered layout size, assert-checked inside).
        unsafe {
            world
                .add_component_by_id(entity, cid, buf, size)
                .expect("native script column insert must succeed");
            // The instance was moved out; free only the raw scratch bytes.
            dealloc(buf, layout);
        }
        InitOutcome::Attached
    } else {
        // SAFETY: `buf` holds a live, initialized instance; drop it as the script
        // type (freeing any heap its `Default` owns), then free the scratch.
        unsafe {
            (entry.drop_in_place())(buf.cast());
            dealloc(buf, layout);
        }
        InitOutcome::Failed(status)
    }
}

/// Remove `name` from the entity's `PendingScriptFields` (single-owner consume).
fn consume_name(world: &mut World, entity: Entity, pending_id: ComponentTypeId, name: &str) {
    // SAFETY: `pending_id`'s column stores `PendingScriptFields`; `entity` is the
    // one just iterated/attached, alive here, and uniquely borrowed via `&mut`.
    if let Some(ptr) = unsafe { world.get_component_ptr_mut_by_id(entity, pending_id) } {
        let pending = unsafe { &mut *ptr.cast::<PendingScriptFields>() };
        pending.remove(name);
    }
}

/// Fire the attach-time callbacks, mirroring the managed attach gating exactly:
///
/// - **`Awake`** runs iff the script implements it (the thunk's presence *is* the
///   mask - the two are validated consistent at registration). It is *not* gated
///   by enabled/active, matching the managed `call_awake = mask.has(Awake)`.
/// - **`OnEnable`** runs iff the script implements it **and** the script was
///   authored enabled **and** the entity is active in the hierarchy - matching
///   the managed `lifecycle_active = is_enabled() && is_active_in_hierarchy()`.
///
/// Both run *after* full deserialization, so a callback that reads its own
/// `#[field]` sees the authored value, not the default.
#[allow(clippy::too_many_arguments)]
fn run_attach_callbacks(
    world: &mut World,
    ids: &ComponentIds,
    entity: Entity,
    cid: ComponentTypeId,
    entry: &ScriptTypeEntry,
    enabled: bool,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
) {
    if let Some(thunk) = entry.callback(Callback::Awake) {
        dispatch(
            world,
            ids,
            entity,
            cid,
            thunk,
            delta_time,
            fixed_delta_time,
            elapsed,
        );
    }
    if enabled && world.is_active_in_hierarchy(entity) {
        if let Some(thunk) = entry.callback(Callback::OnEnable) {
            dispatch(
                world,
                ids,
                entity,
                cid,
                thunk,
                delta_time,
                fixed_delta_time,
                elapsed,
            );
        }
    }
}

/// Invoke one callback thunk on the entity's live instance, through a fresh
/// [`ScriptCtx`].
#[allow(clippy::too_many_arguments)]
fn dispatch(
    world: &mut World,
    ids: &ComponentIds,
    entity: Entity,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
) {
    // Re-fetch the instance pointer fresh; this releases its world borrow before
    // the context re-borrows the world (the two never overlap at the type level).
    // SAFETY: `cid`'s column stores the script type; `entity` is alive.
    let Some(instance) = (unsafe { world.get_component_ptr_mut_by_id(entity, cid) }) else {
        return;
    };
    let mut ctx = ScriptCtx::new(entity, delta_time, fixed_delta_time, elapsed, world, ids);
    // SAFETY: `instance` is a live instance of the script type; `ctx` is a live
    // `ScriptCtx` over the same world (its exclusive-access invariant holds - no
    // other borrow is live, and structural commands the callback issues are
    // deferred, so `instance` cannot move under it during this call).
    unsafe {
        thunk(instance.cast(), &mut ctx as *mut ScriptCtx);
    }
}

#[cfg(test)]
mod tests;
