//! The native Rust-script attach router.
//!
//! This is the world-exclusive pass that turns *authored* Rust scripts into live
//! ECS state. It scans every entity's
//! [`PendingScriptFields`](acacia_script_fields::PendingScriptFields) - the map
//! the node loader stages per entity - and, for each script name registered in
//! the host [`NativeScriptRegistry`], it:
//!
//! 1. **Meets what the script requires** (`#[script(requires(..))]`): a
//!    required Rust script the entity lacks is attached beside it with its
//!    field defaults, ahead of it, and a required engine component the entity
//!    lacks is added with its defaults,
//! 2. **Default-constructs** an owned script value (the record's
//!    construct thunk),
//! 3. **Deserializes** the authored `#[field]` values onto it (the record's
//!    deserialize thunk) - so the instance is *fully initialized before it ever
//!    enters its column*,
//! 4. **Moves** the initialized value into the entity's typed script column,
//! 5. **Consumes** the name from `PendingScriptFields` - the router is
//!    *single-owner*, so the managed (C#) pass never sees a name a native script
//!    claimed,
//! 6. **Seeds the instance's lifecycle bookkeeping** from the authored `enabled`
//!    flag ([`crate::lifecycle`]) - *before* any callback runs, so a callback
//!    that toggles its own instance writes into a live entry,
//! 7. **Fires the attach-time callbacks** - `Awake` then `OnEnable`, in that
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
use ::alloc::string::String;
use ::alloc::vec::Vec;

use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use {
    acacia_script_fields::{PENDING_SCRIPT_FIELDS_COMPONENT_NAME, PendingScriptFields},
    acacia_scripting_core::{ScriptTypeId, script_commands},
};

use crate::ctx::ScriptSeams;
use crate::invoke::{FrameTiming, invoke_callback};
use crate::lifecycle;
use crate::mask::Callback;
use crate::registry::records::DeserializeStatus;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::transitions::{self, ColumnTransitions};

mod requirements;

/// The outcome of one native attach pass.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NativeAttachReport {
    /// How many native script instances were initialized and attached.
    pub attached: usize,
    /// Per-script failures (deserialization errors, missing columns, or
    /// requirements that cannot be met).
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeAttachError {
    /// The deserialize thunk rejected the authored payload with this status. The
    /// name is consumed (single-owner) and no instance is attached.
    Deserialize(DeserializeStatus),
    /// The script is registered but its blob column is not (the storage pass
    /// must run before attach). The name is *left pending* so a later pass, once
    /// the column exists, can attach it. Unreachable when boot orders the passes
    /// correctly; recorded rather than panicked so a mis-ordering is visible.
    ColumnNotRegistered,
    /// Something the script requires is missing and cannot be added; the
    /// detail names it and why. The name is consumed (single-owner) and no
    /// instance is attached, and neither is whatever requires this script.
    UnmetRequirement(String),
    #[cfg(feature = "replication")]
    MissingExistingStorage,
}

/// A native script staged for attach, captured while the world was borrowed
/// immutably so the mutating second phase owns all its inputs.
struct Staged {
    entity: Entity,
    name: String,
    id: ScriptTypeId,
    blob: Vec<u8>,
    enabled: bool,
    #[cfg(feature = "replication")]
    existing_storage: bool,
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
    // Deterministic attach order (HashMap iteration is not): by entity, then
    // name, except that a script follows the scripts it requires.
    staged.sort_by(|a, b| {
        a.entity
            .index()
            .cmp(&b.entity.index())
            .then_with(|| a.name.cmp(&b.name))
    });
    for failure in requirements::complete_requirements(world, registry, &mut staged) {
        consume_name(world, failure.entity, pending_id, &failure.script);
        report.failures.push(failure);
    }
    if staged.is_empty() {
        return report;
    }

    // Attach-time callbacks need a context; build the timing and a fresh resolver
    // once for the whole pass.
    let timing = FrameTiming::read(world);
    let seams = registry.seams();
    let owns_deferred_scope = !script_commands::is_deferred_for(world);
    // The scope owns `world` for the pass; every use below reborrows it back.
    let mut scope = script_commands::DeferredWorldScope::enter(world);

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

        #[cfg(feature = "replication")]
        if item.existing_storage && scope.world().component_added_at(item.entity, cid).is_none() {
            consume_name(scope.world(), item.entity, pending_id, &item.name);
            report.failures.push(NativeAttachFailure {
                entity: item.entity,
                script: item.name,
                error: NativeAttachError::MissingExistingStorage,
            });
            continue;
        }
        #[cfg(feature = "replication")]
        let outcome = if item.existing_storage {
            InitOutcome::Attached
        } else {
            init_and_insert(scope.world(), item.entity, cid, entry, &item.blob)
        };
        #[cfg(not(feature = "replication"))]
        let outcome = init_and_insert(scope.world(), item.entity, cid, entry, &item.blob);
        match outcome {
            InitOutcome::Attached => {
                consume_name(scope.world(), item.entity, pending_id, &item.name);
                // Seed the lifecycle bookkeeping *before* the attach callbacks, so
                // a callback's own `set_script_enabled` writes into a live entry
                // that a later seed cannot clobber.
                scope
                    .world()
                    .set_instance_enabled_by_id(item.entity, cid, 0, item.enabled);
                lifecycle::states_mut(scope.world()).seed_attached(item.entity, cid);
                run_attach_callbacks(scope.world(), &seams, item.entity, cid, entry, timing);
                report.attached += 1;
            }
            InitOutcome::Failed(status) => {
                // Single-owner: this native name is claimed even on failure, so
                // the managed pass never re-attempts it. Report it instead.
                consume_name(scope.world(), item.entity, pending_id, &item.name);
                report.failures.push(NativeAttachFailure {
                    entity: item.entity,
                    script: item.name,
                    error: NativeAttachError::Deserialize(status),
                });
            }
        }
    }

    scope.commit();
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
    for entity in world.entities() {
        let Some(row) = WorldAccess::from_shared(world).component_row_by_id(entity, pending_id)
        else {
            continue;
        };
        let pending = row.project(|slot| {
            slot.typed::<PendingScriptFields>()
                .expect("pending script fields column must be typed")
        });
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
                #[cfg(feature = "replication")]
                existing_storage: pending.origin(name)
                    == Some(acacia_script_fields::PendingScriptFieldOrigin::ExistingNativeStorage),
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

fn init_and_insert(
    world: &mut World,
    entity: Entity,
    cid: ComponentTypeId,
    entry: &ScriptTypeEntry,
    blob: &[u8],
) -> InitOutcome {
    let mut instance = (entry.construct())();
    let status = (entry.deserialize())(instance.as_mut(), blob);
    if status.is_ok() {
        world
            .add_boxed_component_by_id(entity, cid, instance)
            .expect("native script column insert must succeed");
        InitOutcome::Attached
    } else {
        InitOutcome::Failed(status)
    }
}

/// Remove `name` from the entity's `PendingScriptFields` (single-owner consume).
fn consume_name(world: &mut World, entity: Entity, pending_id: ComponentTypeId, name: &str) {
    let remove_component = {
        let cell = WorldAccess::from_world(world);
        match cell.component_row_mut_by_id_unasserted(entity, pending_id) {
            Some(mut row) => {
                let pending = row
                    .typed_mut::<PendingScriptFields>()
                    .expect("pending script fields column must be typed");
                pending.remove(name);
                pending.is_empty()
            }
            _ => false,
        }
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
/// - That same `enabled && is_active_in_hierarchy` is recorded as the
///   instance's `lifecycle_active` before `OnEnable` runs, so teardown's
///   `OnDisable` pairs with it and a toggle `OnEnable` issues lands against it.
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
    transitions::settle(
        world,
        seams,
        timing,
        entity,
        cid,
        ColumnTransitions::of(entry),
    );
}

#[cfg(test)]
#[path = "tests/attach/mod.rs"]
mod tests;
