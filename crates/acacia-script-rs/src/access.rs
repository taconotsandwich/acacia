//! Declared-access resolution: `#[script(access(..))]` name lists -> real
//! [`acacia_ecs::Access`].
//!
//! A script may declare, per axis, the components and resources it reads and
//! writes, carried verbatim as name strings through the
//! ABI record and mirrored into each [`ScriptTypeEntry`](crate::registry)). This
//! module is the host-side step that turns those *names* into a validated,
//! id-resolved [`Access`] the parallel runner hands the scheduler for
//! conflict detection. It runs at wiring time - the same host-side moment
//! [`register_script_components`](crate::storage) issues each script's column id -
//! and stores the result in the registry beside that id, reachable through
//! [`ScriptTypeEntry::resolved_access`](crate::registry::ScriptTypeEntry::resolved_access).
//!
//! # How each axis resolves
//!
//! - **Components (reads/writes).** A declared component name is matched against
//!   the host's component registry by string - the exact seam
//!   [`ScriptCtx`](crate::ctx) uses (`info.name == name`), never
//!   `ComponentTypeId::of` (the identity landmine). This resolves **engine**
//!   components (registered under their bare `#[derive(Component)]` ident, e.g.
//!   `"LocalTransform3D"`) and **other Rust script structs** (registered under
//!   their full `<crate>::<Ident>` name) uniformly, because a script struct *is*
//!   an ECS component. So a script may declare access to another script's type by
//!   naming it - resolution runs after *every* script column is registered, so a
//!   forward reference to a sibling script resolves.
//! - **Resources (reads/writes).** Engine resources are keyed purely by
//!   [`TypeId`](std::any::TypeId); there is no resource *name* registry anywhere
//!   in the engine (the [`Resource`] trait is a bare marker, and `Resources` is a
//!   `TypeId`-keyed map). So a declared resource name is resolved against a
//!   [`ResourceAccessRegistry`]: a small, host-supplied allowlist mapping the
//!   canonical name of each script-facing resource to its real
//!   `TypeId::of::<R>()` *and* to the host-instantiated accessors a script
//!   reaches it through. A name absent from it is a hard load error. This keeps
//!   honest (no synthesized ids) and narrow (a curated, growing set the host
//!   owns), and mirrors how component names register - without inventing an
//!   engine-wide resource-name registry.
//! - **Events (reads).** Event queues are `TypeId`-keyed too, and are a *field*
//!   of the world rather than a resource, so they get their own allowlist with
//!   the same shape: an [`EventAccessRegistry`] maps a canonical event name to
//!   its real `TypeId::of::<E>()` and to the host-instantiated stream reader.
//!   Only reads exist - a script observes engine events, it does not publish
//!   them - so there is one `event_read(..)` list and no write axis.
//!
//! # Why the registry carries accessors, not just ids
//!
//! A `TypeId` is process-global data only within *one* compilation graph. A
//! script plugin cdylib is its own graph: a plugin-side `TypeId::of::<R>()` does
//! not equal the host's, so neither `World::get_resource::<R>()` nor the
//! `TypeId`-keyed `Resources` map can be driven from plugin code - the lookup
//! silently misses and every resource reads back as absent. This is the exact
//! landmine [`ComponentIds`](crate::ComponentIds) fixes for components, and the
//! fix here is the same shape: the *name* is the cross-boundary identity, and
//! the host hands back the data. [`ResourceAccessRegistry::register`] is called
//! on the host, so the accessor fn pointers it stores are monomorphized there
//! and capture the **host** `TypeId` internally. A plugin resolves its `R` to a
//! name, looks the name up, and calls the host's accessor - no plugin-local
//! `TypeId` ever reaches the resource map.
//!
//! # The self-access rule
//!
//! A script always receives `&mut self` and mutates its own column every tick, so
//! its own [`ComponentTypeId`] is *implicitly* a component write. That implicit
//! write is **auto-added** to every resolved [`Access`] - which is load-bearing
//! for soundness: it is exactly what makes the runner serialize this script
//! against another script that declares cross-type write access to it. Because
//! the write is implicit, declaring access to one's *own* type (on any axis) is
//! redundant and is a hard error ([`AccessResolveError::SelfAccess`]), so the
//! model has one honest source for self-access.
//!
//! # Duplicates and conflicts (mirrors the ecs model)
//!
//! Names are resolved into id *sets*, so a repeated name on one axis dedupes
//! silently. Declaring the *same* component (or resource) as both a read and a
//! write is contradictory - [`Access`] itself treats read+write of one id as a
//! conflict - so it is a hard error rather than a silent widening.

use core::ffi::c_void;
use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;

use acacia_ecs::{Access, ComponentTypeId, Resource, UnsafeWorldCell, World};

use crate::registry::NativeScriptRegistry;

mod events;

pub use events::{event_name, EventAccessRegistry, EventAccessor, EventReadFn};

/// Reads the erased address of resource `R` out of a world, or `None` if it is
/// absent. The world is passed as an erased `*mut World` so the signature is
/// pointer-only and identical on both sides of the plugin boundary.
///
/// # Safety
///
/// The pointer must address one live [`World`], and the caller must hold no
/// mutable reference to the same resource for the returned pointer's life.
pub type ResourceReadFn = unsafe extern "C" fn(world: *mut c_void) -> Option<NonNull<u8>>;

/// Exclusive counterpart to [`ResourceReadFn`].
///
/// # Safety
///
/// The pointer must address one live [`World`], and the caller must hold no
/// other reference to the same resource for the returned pointer's life.
pub type ResourceWriteFn = unsafe extern "C" fn(world: *mut c_void) -> Option<NonNull<u8>>;

/// One exposed resource's host-side identity: the real host [`TypeId`] plus the
/// two host-instantiated accessors a script reaches the value through.
///
/// # Layout trust
///
/// The accessors hand back an **erased** address that the caller casts to its own
/// `&R` / `&mut R`. That is sound only because the host and a script plugin
/// compile the *same* `R` from the same source tree with the same toolchain, so
/// the struct layouts are identical. This is the same standing assumption the
/// component seam already makes when it casts a column pointer to a script-side
/// `&mut T` (see [`ComponentIds`](crate::ComponentIds)); nothing here widens it.
#[derive(Clone, Copy, Debug)]
pub struct ResourceAccessor {
    type_id: TypeId,
    read: ResourceReadFn,
    write: ResourceWriteFn,
}

impl ResourceAccessor {
    /// The resource's **host** [`TypeId`] - the identity the world's resource map
    /// and every resolved [`Access`] are keyed by.
    pub fn type_id(&self) -> TypeId {
        self.type_id
    }

    /// The host-instantiated shared accessor.
    pub fn read_fn(&self) -> ResourceReadFn {
        self.read
    }

    /// The host-instantiated exclusive accessor.
    pub fn write_fn(&self) -> ResourceWriteFn {
        self.write
    }
}

/// Read `R` out of `world` without forming a `&World` or a `&Resources` mutable
/// borrow, so this is equally valid under an exclusive borrow and inside a
/// declared parallel window. Monomorphized wherever
/// [`ResourceAccessRegistry::register`] is called - the host - so `TypeId::of::<R>()`
/// inside the resource map is the host's.
///
/// # Safety
///
/// See [`ResourceReadFn`].
unsafe extern "C" fn read_resource<R: Resource>(world: *mut c_void) -> Option<NonNull<u8>> {
    // SAFETY: the caller guarantees `world` addresses one live `World`.
    let cell = unsafe { UnsafeWorldCell::new_raw(world.cast::<World>()) };
    // SAFETY: the caller guarantees no mutable reference to `R` is live; the
    // shared `&Resources` projection forms no `&World`.
    let value = unsafe { cell.resources().get_unchecked::<R>() }?;
    Some(NonNull::from(value).cast::<u8>())
}

/// Exclusive counterpart to [`read_resource`].
///
/// # Safety
///
/// See [`ResourceWriteFn`].
unsafe extern "C" fn write_resource<R: Resource>(world: *mut c_void) -> Option<NonNull<u8>> {
    // SAFETY: the caller guarantees `world` addresses one live `World`.
    let cell = unsafe { UnsafeWorldCell::new_raw(world.cast::<World>()) };
    // SAFETY: the caller guarantees no other reference to `R` is live. The
    // `&Resources` borrow is *shared* on purpose: `Resources` hands out per-slot
    // exclusive references through `&self`, so a concurrent worker holding a
    // different resource is not aliased.
    let value = unsafe { cell.resources().get_unchecked_mut::<R>() }?;
    Some(NonNull::from(value).cast::<u8>())
}

/// The canonical script-facing name of type `T`: the last `::` segment of its
/// [`type_name`](std::any::type_name), with any generic arguments dropped
/// (`acacia_scripting_core::time::TimeResource` -> `"TimeResource"`).
///
/// This is the **one** derivation every name-keyed seam in this crate shares -
/// [`resource_name`] and [`event_name`] are both it - and both sides of the
/// plugin boundary run it: the host registers under the name it produces and a
/// plugin resolves through the same call, so the key and the lookup cannot
/// drift. Two exposed types whose last segments collide cannot both be exposed:
/// the host owns each allowlist and would see the second `register` overwrite
/// the first.
pub(crate) fn base_type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    let base = match full.find('<') {
        Some(at) => &full[..at],
        None => full,
    };
    match base.rfind("::") {
        Some(at) => &base[at + 2..],
        None => base,
    }
}

/// The canonical script-facing name of resource type `R` (see
/// [`base_type_name`]).
pub fn resource_name<R: ?Sized>() -> &'static str {
    base_type_name::<R>()
}

/// A host-supplied allowlist mapping a resource's canonical *name* to its real
/// host identity and accessors ([`ResourceAccessor`]), so both declared
/// `resource_read`/`resource_write` names *and* a script's `cx.resource::<R>()`
/// resolve through one table.
///
/// The engine keys resources by [`TypeId`] alone and has no name registry, so the
/// host builds this from the concrete resource types it chooses to expose to
/// script access (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any resource name that is not
/// present, which keeps resource access honest: only resources the host can
/// actually name resolve, and to their *real* ids - from a plugin exactly as from
/// the host image.
#[derive(Default, Clone, Debug)]
pub struct ResourceAccessRegistry {
    by_name: HashMap<String, ResourceAccessor>,
}

impl ResourceAccessRegistry {
    /// An empty registry (no resource names resolve).
    pub fn new() -> Self {
        Self::default()
    }

    /// Expose resource type `R` under its canonical [`resource_name`].
    ///
    /// Everything stored is computed *here*, on the host: the id is
    /// `TypeId::of::<R>()`, so it matches the id the world stores `R` under, and
    /// both accessors are monomorphized in this crate's host copy, so they carry
    /// that same host id inside. Calling either from a plugin is an ordinary
    /// in-process indirect call.
    pub fn register<R: Resource>(&mut self) {
        self.by_name.insert(
            resource_name::<R>().to_owned(),
            ResourceAccessor {
                type_id: TypeId::of::<R>(),
                read: read_resource::<R>,
                write: write_resource::<R>,
            },
        );
    }

    /// Resolve a resource `name` to its host identity and accessors, or `None` if
    /// the name is not in the allowlist.
    pub fn resolve(&self, name: &str) -> Option<ResourceAccessor> {
        self.by_name.get(name).copied()
    }

    /// Number of exposed resource names.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether no resource names are exposed.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

/// Which declared-access list a name came from. Its [`label`](Self::label) is the
/// exact `#[script(access(..))]` keyword, so an error points at the list the
/// author wrote.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccessAxis {
    /// `read(..)`.
    ComponentRead,
    /// `write(..)`.
    ComponentWrite,
    /// `resource_read(..)`.
    ResourceRead,
    /// `resource_write(..)`.
    ResourceWrite,
    /// `event_read(..)`.
    EventRead,
}

impl AccessAxis {
    /// The `#[script(access(..))]` keyword for this axis.
    pub fn label(self) -> &'static str {
        match self {
            Self::ComponentRead => "read",
            Self::ComponentWrite => "write",
            Self::ResourceRead => "resource_read",
            Self::ResourceWrite => "resource_write",
            Self::EventRead => "event_read",
        }
    }
}

/// A hard, actionable declared-access failure. Every variant names the offending
/// script, the axis (list) at fault, and the offending name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AccessResolveError {
    /// A declared component name matched no registered component (engine
    /// component or Rust script struct).
    UnknownComponent {
        /// The script whose declaration was being resolved.
        script: String,
        /// The list the name came from.
        axis: AccessAxis,
        /// The unresolvable component name.
        name: String,
    },
    /// A declared resource name is not in the host's [`ResourceAccessRegistry`].
    UnknownResource {
        /// The script whose declaration was being resolved.
        script: String,
        /// The list the name came from.
        axis: AccessAxis,
        /// The unresolvable resource name.
        name: String,
    },
    /// A declared event name is not in the host's [`EventAccessRegistry`].
    UnknownEvent {
        /// The script whose declaration was being resolved.
        script: String,
        /// The list the name came from (always
        /// [`EventRead`](AccessAxis::EventRead)).
        axis: AccessAxis,
        /// The unresolvable event name.
        name: String,
    },
    /// A script declared access to its own type. `&mut self` access is implicit
    /// and must not be declared.
    SelfAccess {
        /// The offending script.
        script: String,
        /// The list the self-reference appeared in.
        axis: AccessAxis,
        /// The self name as written.
        name: String,
    },
    /// A component appears in both the read and write lists.
    ComponentReadWriteConflict {
        /// The offending script.
        script: String,
        /// The component named on both axes.
        name: String,
    },
    /// A resource appears in both the read and write lists.
    ResourceReadWriteConflict {
        /// The offending script.
        script: String,
        /// The resource named on both axes.
        name: String,
    },
    /// A non-exclusive script had no column id when resolution ran - an internal
    /// ordering bug ([`resolve_script_access`] must run *after*
    /// [`register_script_components`](crate::storage)).
    ComponentIdUnassigned {
        /// The affected script.
        script: String,
    },
}

impl std::fmt::Display for AccessResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownComponent { script, axis, name } => write!(
                f,
                "script `{script}` declares `{}` access to unknown component `{name}`: \
                 no component is registered under that name",
                axis.label()
            ),
            Self::UnknownResource { script, axis, name } => write!(
                f,
                "script `{script}` declares `{}` access to unknown resource `{name}`: \
                 it is not among the resources scripts may declare access to",
                axis.label()
            ),
            Self::UnknownEvent { script, axis, name } => write!(
                f,
                "script `{script}` declares `{}` access to unknown event `{name}`: \
                 it is not among the events scripts may declare access to",
                axis.label()
            ),
            Self::SelfAccess { script, axis, name } => write!(
                f,
                "script `{script}` declares `{}` access to its own type `{name}`: \
                 a script's access to itself is implicit (`&mut self`) and must not be declared",
                axis.label()
            ),
            Self::ComponentReadWriteConflict { script, name } => write!(
                f,
                "script `{script}` declares both read and write access to component `{name}`: \
                 declare only the stronger `write`"
            ),
            Self::ResourceReadWriteConflict { script, name } => write!(
                f,
                "script `{script}` declares both read and write access to resource `{name}`: \
                 declare only the stronger `resource_write`"
            ),
            Self::ComponentIdUnassigned { script } => write!(
                f,
                "internal error: script `{script}` has no component id when resolving access; \
                 resolve_script_access must run after register_script_components"
            ),
        }
    }
}

impl std::error::Error for AccessResolveError {}

/// Resolve every not-yet-resolved *non-exclusive* script's declared access into a
/// real [`Access`], storing it in the script's registry entry.
///
/// Runs at wiring, right after [`register_script_components`](crate::storage) has
/// minted every script column, so a script that declares access to a sibling
/// script type resolves too. Exclusive scripts ([`is_exclusive`]) are skipped:
/// they carry no `Access` and are run alone by the runner. The pass is:
///
/// - **Idempotent** - an entry that already has a resolved `Access` is skipped.
/// - **All-or-nothing** - the first error returns before any entry is mutated, so
///   a bad declaration leaves the registry exactly as it was, and boot fails with
///   a message naming the script, the list, and the offending name.
///
/// [`is_exclusive`]: crate::registry::ScriptTypeEntry::is_exclusive
pub fn resolve_script_access(
    world: &World,
    registry: &mut NativeScriptRegistry,
) -> Result<(), AccessResolveError> {
    // The allowlists the host installed on this registry are the same tables a
    // live `ScriptCtx` resolves through, so a declaration and the runtime reach
    // cannot disagree. Cloned (`Arc`s) up front to release the shared borrow.
    let resources = registry.resource_access().clone();
    let events = registry.event_access().clone();
    // Stage every resolution while borrowing the registry immutably, so the first
    // failure returns before any entry is touched (all-or-nothing).
    let mut resolved: Vec<(crate::ScriptTypeId, Access)> = Vec::new();
    for entry in registry.iter() {
        if entry.is_exclusive() || entry.resolved_access().is_some() {
            continue;
        }
        let access = resolve_entry(entry, world, &resources, &events)?;
        resolved.push((entry.type_id(), access));
    }
    for (id, access) in resolved {
        registry
            .assign_resolved_access(id, access)
            .expect("script type was iterated from this registry");
    }
    Ok(())
}

/// Resolve one non-exclusive script entry's declared name lists into an
/// [`Access`], applying the self-access rule and read/write-conflict checks.
fn resolve_entry(
    entry: &crate::registry::ScriptTypeEntry,
    world: &World,
    resources: &ResourceAccessRegistry,
    events: &EventAccessRegistry,
) -> Result<Access, AccessResolveError> {
    let script = entry.name().as_str();
    let self_id =
        entry
            .component_type_id()
            .ok_or_else(|| AccessResolveError::ComponentIdUnassigned {
                script: script.to_owned(),
            })?;

    // Component reads -> id set (repeated names dedupe; self is rejected).
    let mut read_ids: HashSet<ComponentTypeId> = HashSet::new();
    for name in entry.component_reads() {
        let id =
            resolve_component(world, name).ok_or_else(|| AccessResolveError::UnknownComponent {
                script: script.to_owned(),
                axis: AccessAxis::ComponentRead,
                name: name.clone(),
            })?;
        if id == self_id {
            return Err(AccessResolveError::SelfAccess {
                script: script.to_owned(),
                axis: AccessAxis::ComponentRead,
                name: name.clone(),
            });
        }
        read_ids.insert(id);
    }

    // Component writes -> id set (self rejected; overlap with reads rejected).
    let mut write_ids: HashSet<ComponentTypeId> = HashSet::new();
    for name in entry.component_writes() {
        let id =
            resolve_component(world, name).ok_or_else(|| AccessResolveError::UnknownComponent {
                script: script.to_owned(),
                axis: AccessAxis::ComponentWrite,
                name: name.clone(),
            })?;
        if id == self_id {
            return Err(AccessResolveError::SelfAccess {
                script: script.to_owned(),
                axis: AccessAxis::ComponentWrite,
                name: name.clone(),
            });
        }
        if read_ids.contains(&id) {
            return Err(AccessResolveError::ComponentReadWriteConflict {
                script: script.to_owned(),
                name: name.clone(),
            });
        }
        write_ids.insert(id);
    }

    // Resource reads -> TypeId set (repeated names dedupe).
    let mut res_read_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.resource_reads() {
        let tid = resources
            .resolve(name)
            .ok_or_else(|| AccessResolveError::UnknownResource {
                script: script.to_owned(),
                axis: AccessAxis::ResourceRead,
                name: name.clone(),
            })?
            .type_id();
        res_read_ids.insert(tid);
    }

    // Resource writes -> TypeId set (overlap with resource reads rejected).
    let mut res_write_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.resource_writes() {
        let tid = resources
            .resolve(name)
            .ok_or_else(|| AccessResolveError::UnknownResource {
                script: script.to_owned(),
                axis: AccessAxis::ResourceWrite,
                name: name.clone(),
            })?
            .type_id();
        if res_read_ids.contains(&tid) {
            return Err(AccessResolveError::ResourceReadWriteConflict {
                script: script.to_owned(),
                name: name.clone(),
            });
        }
        res_write_ids.insert(tid);
    }

    // Event reads -> TypeId set (repeated names dedupe). Reads are the only event
    // axis a script has, so there is no conflict rule to apply here.
    let mut event_read_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.event_reads() {
        let tid = events
            .resolve(name)
            .ok_or_else(|| AccessResolveError::UnknownEvent {
                script: script.to_owned(),
                axis: AccessAxis::EventRead,
                name: name.clone(),
            })?
            .type_id();
        event_read_ids.insert(tid);
    }

    // Assemble the Access. The implicit `&mut self` write goes in first; the
    // deduped, non-overlapping id sets follow, so none of `Access`'s own
    // read-after-write / double-write assertions can trip.
    let mut access = Access::new();
    access.add_component_write(self_id);
    for id in write_ids {
        access.add_component_write(id);
    }
    for id in read_ids {
        access.add_component_read(id);
    }
    for tid in res_write_ids {
        access.add_resource_write(tid);
    }
    for tid in res_read_ids {
        access.add_resource_read(tid);
    }
    for tid in event_read_ids {
        access.add_event_read(tid);
    }
    Ok(access)
}

/// Resolve a component name to its host id by scanning the world's component
/// registry - the one identity seam (`info.name == name`), never
/// `ComponentTypeId::of`. Covers engine components and Rust script structs alike.
fn resolve_component(world: &World, name: &str) -> Option<ComponentTypeId> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == name)
        .map(|info| info.type_id)
}

// Deliberately no `#[path]`: it would root this module's own submodules at
// `access/`, so `tests`'s `events` submodule would resolve to `access/events.rs`
// - the module beside it - instead of `access/tests/events.rs`.
#[cfg(test)]
mod tests;
