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
//!   [`TypeId`](core::any::TypeId); there is no resource *name* registry anywhere
//!   in the engine (the [`Resource`] trait is a bare marker, and `Resources` is a
//!   `TypeId`-keyed map). So a declared resource name is resolved against a
//!   [`ResourceAccessRegistry`]: a small, host-supplied allowlist mapping the
//!   canonical name of each script-facing resource to its real
//!   `TypeId::of::<R>()` and to the layout the host compiled it with. A name
//!   absent from it is a hard load error. This keeps resource access honest (no
//!   synthesized ids) and narrow (a curated, growing set the host owns), and
//!   mirrors how component names register - without inventing an engine-wide
//!   resource-name registry.
//! - **Events (reads).** Event queues are `TypeId`-keyed too, and are a *field*
//!   of the world rather than a resource, so they get their own allowlist with
//!   the same shape: an [`EventAccessRegistry`] maps a canonical event name to
//!   its real `TypeId::of::<E>()` and the host's element layout.
//!   Only reads exist - a script observes engine events, it does not publish
//!   them - so there is one `event_read(..)` list and no write axis.
//!
//! # Why the registry carries ids, not just names
//!
//! A declared name has to become the *same* id the scheduler's conflict graph
//! and the world's own maps are keyed by, or the declaration means nothing: a
//! synthesized id would let two scripts that both declare `resource_write(Time)`
//! run concurrently. So the host registers each exposed type from its own
//! `TypeId::of::<R>()`, and resolution either finds that id or fails loudly.
//! This is the resource/event half of what
//! [`ComponentIds`](crate::ComponentIds) does on the component axis, where the
//! host-issued [`ComponentTypeId`] plays the same part. Reading and writing the
//! values themselves needs nothing further from the table: the scoped accessors
//! ([`read_resource`], [`write_resource`], [`read_event_stream`]) borrow the
//! datum out of the world view the caller already holds and hand back the
//! guard, so no address and no lifetime is ever laundered through the seam.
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

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::any::TypeId;

use acacia_core::__private::collections::{HashMap, HashSet};

use acacia_ecs::{Access, ComponentTypeId, World};

use crate::registry::NativeScriptRegistry;

mod components;
mod events;
mod resources;

pub use components::read_component;
pub use events::{EventAccessRegistry, EventAccessor, event_name, read_event_stream};
pub use resources::{
    ResourceAccessRegistry, ResourceAccessor, read_resource, resource_name, write_resource,
};

/// The canonical script-facing name of type `T`: the last `::` segment of its
/// [`type_name`](core::any::type_name), with any generic arguments dropped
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
    let full = core::any::type_name::<T>();
    let base = match full.find('<') {
        Some(at) => &full[..at],
        None => full,
    };
    match base.rfind("::") {
        Some(at) => &base[at + 2..],
        None => base,
    }
}

/// Which declared-access list a name came from. Its [`label`](Self::label) is the
/// exact `#[script(access(..))]` keyword, so an error points at the list the
/// author wrote.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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

    /// Map a wire [`CLAIM_AXIS_*`](crate::registry::records::CLAIM_AXIS_COUNT) value to its
    /// axis, or `None` for an out-of-range value (a malformed manifest).
    pub fn from_claim_axis(raw: usize) -> Option<Self> {
        use crate::registry::records::{
            CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_EVENT_READ,
            CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE,
        };
        match raw {
            CLAIM_AXIS_COMPONENT_READ => Some(Self::ComponentRead),
            CLAIM_AXIS_COMPONENT_WRITE => Some(Self::ComponentWrite),
            CLAIM_AXIS_RESOURCE_READ => Some(Self::ResourceRead),
            CLAIM_AXIS_RESOURCE_WRITE => Some(Self::ResourceWrite),
            CLAIM_AXIS_EVENT_READ => Some(Self::EventRead),
            _ => None,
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
    /// A script's layout claim for a declared name disagrees with the host's
    /// layout for the type that name resolved to: the plugin was compiled
    /// against different engine sources than the running host, and letting it
    /// touch the value would be memory corruption, not a wrong answer.
    LayoutMismatch {
        /// The script whose claim failed.
        script: String,
        /// The list the claimed name came from.
        axis: AccessAxis,
        /// The claimed name.
        name: String,
        /// The plugin's `size_of` for the type.
        declared_size: usize,
        /// The plugin's `align_of` for the type.
        declared_align: usize,
        /// The host's `size_of` for the resolved type.
        host_size: usize,
        /// The host's `align_of` for the resolved type.
        host_align: usize,
    },
}

impl core::fmt::Display for AccessResolveError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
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
            Self::LayoutMismatch {
                script,
                axis,
                name,
                declared_size,
                declared_align,
                host_size,
                host_align,
            } => write!(
                f,
                "script `{script}` declares `{}` access to `{name}` with layout \
                 size {declared_size}/align {declared_align}, but the host's `{name}` has \
                 size {host_size}/align {host_align}: the plugin was built against different \
                 engine sources; rebuild it against the running engine",
                axis.label()
            ),
        }
    }
}

impl core::error::Error for AccessResolveError {}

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

    // The script's layout claims, keyed for lookup at each resolution site. A
    // claim's (axis, name) is registration-validated to appear in the matching
    // declared list, so every claim in this map is visited by exactly one of
    // the loops below - none can go silently unchecked.
    let claims: HashMap<(AccessAxis, &str), (usize, usize)> = entry
        .layout_claims()
        .iter()
        .map(|c| ((c.axis, c.name.as_str()), (c.size, c.align)))
        .collect();
    let check_claim = |axis: AccessAxis,
                       name: &String,
                       host_size: usize,
                       host_align: usize|
     -> Result<(), AccessResolveError> {
        let Some(&(declared_size, declared_align)) = claims.get(&(axis, name.as_str())) else {
            return Ok(());
        };
        if declared_size == host_size && declared_align == host_align {
            return Ok(());
        }
        Err(AccessResolveError::LayoutMismatch {
            script: script.to_owned(),
            axis,
            name: name.clone(),
            declared_size,
            declared_align,
            host_size,
            host_align,
        })
    };

    // Component reads -> id set (repeated names dedupe; self is rejected).
    let mut read_ids: HashSet<ComponentTypeId> = HashSet::new();
    for name in entry.component_reads() {
        let (id, layout) =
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
        check_claim(
            AccessAxis::ComponentRead,
            name,
            layout.size(),
            layout.align(),
        )?;
        read_ids.insert(id);
    }

    // Component writes -> id set (self rejected; overlap with reads rejected).
    let mut write_ids: HashSet<ComponentTypeId> = HashSet::new();
    for name in entry.component_writes() {
        let (id, layout) =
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
        check_claim(
            AccessAxis::ComponentWrite,
            name,
            layout.size(),
            layout.align(),
        )?;
        write_ids.insert(id);
    }

    // Resource reads -> TypeId set (repeated names dedupe).
    let mut res_read_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.resource_reads() {
        let accessor =
            resources
                .resolve(name)
                .ok_or_else(|| AccessResolveError::UnknownResource {
                    script: script.to_owned(),
                    axis: AccessAxis::ResourceRead,
                    name: name.clone(),
                })?;
        check_claim(
            AccessAxis::ResourceRead,
            name,
            accessor.size(),
            accessor.align(),
        )?;
        res_read_ids.insert(accessor.type_id());
    }

    // Resource writes -> TypeId set (overlap with resource reads rejected).
    let mut res_write_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.resource_writes() {
        let accessor =
            resources
                .resolve(name)
                .ok_or_else(|| AccessResolveError::UnknownResource {
                    script: script.to_owned(),
                    axis: AccessAxis::ResourceWrite,
                    name: name.clone(),
                })?;
        if res_read_ids.contains(&accessor.type_id()) {
            return Err(AccessResolveError::ResourceReadWriteConflict {
                script: script.to_owned(),
                name: name.clone(),
            });
        }
        check_claim(
            AccessAxis::ResourceWrite,
            name,
            accessor.size(),
            accessor.align(),
        )?;
        res_write_ids.insert(accessor.type_id());
    }

    // Event reads -> TypeId set (repeated names dedupe). Reads are the only event
    // axis a script has, so there is no conflict rule to apply here.
    let mut event_read_ids: HashSet<TypeId> = HashSet::new();
    for name in entry.event_reads() {
        let accessor = events
            .resolve(name)
            .ok_or_else(|| AccessResolveError::UnknownEvent {
                script: script.to_owned(),
                axis: AccessAxis::EventRead,
                name: name.clone(),
            })?;
        check_claim(
            AccessAxis::EventRead,
            name,
            accessor.size(),
            accessor.align(),
        )?;
        event_read_ids.insert(accessor.type_id());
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

/// Resolve a component name to its host id and layout by scanning the world's
/// component registry - the one identity seam (`info.name == name`), never
/// `ComponentTypeId::of`. Covers engine components and Rust script structs
/// alike. The layout rides along so a layout claim on the name can be checked
/// against the host's own record of the type.
fn resolve_component(world: &World, name: &str) -> Option<(ComponentTypeId, core::alloc::Layout)> {
    world
        .component_registry()
        .iter()
        .find(|info| info.name == name)
        .map(|info| (info.type_id, info.layout))
}

// Deliberately no `#[path]`: it would root this module's own submodules at
// `access/`, so `tests`'s `events` submodule would resolve to `access/events.rs`
// - the module beside it - instead of `access/tests/events.rs`.
#[cfg(test)]
#[path = "tests/access/mod.rs"]
mod tests;
