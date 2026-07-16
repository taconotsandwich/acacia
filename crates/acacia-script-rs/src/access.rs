//! Declared-access resolution: `#[script(access(..))]` name lists -> real
//! [`acacia_ecs::Access`].
//!
//! A script may declare, per axis, the components and resources it reads and
//! writes (parsed since commit 3, carried verbatim as name strings through the
//! ABI record and mirrored into each [`ScriptTypeEntry`](crate::registry)). This
//! module is the host-side step that turns those *names* into a validated,
//! id-resolved [`Access`] the parallel runner (commit 12) hands the scheduler for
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
//!   `TypeId::of::<R>()`. A name absent from it is a hard load error. This keeps
//!   v1 honest (no synthesized ids) and narrow (a curated, growing set the host
//!   owns), and mirrors how component names register - without inventing an
//!   engine-wide resource-name registry.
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

use std::any::TypeId;
use std::collections::{HashMap, HashSet};

use acacia_ecs::{Access, ComponentTypeId, Resource, World};

use crate::registry::NativeScriptRegistry;

/// A host-supplied allowlist mapping a resource's canonical *name* to its real
/// [`TypeId`], so declared `resource_read`/`resource_write` names can be resolved.
///
/// The engine keys resources by [`TypeId`] alone and has no name registry, so the
/// host builds this from the concrete resource types it chooses to expose to
/// script access (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any declared resource name
/// that is not present, which is what keeps v1 resource declarations honest: only
/// resources the host can actually name resolve, and to their *real* ids.
#[derive(Default, Clone, Debug)]
pub struct ResourceAccessRegistry {
    by_name: HashMap<String, TypeId>,
}

impl ResourceAccessRegistry {
    /// An empty registry (no resource names resolve).
    pub fn new() -> Self {
        Self::default()
    }

    /// Expose resource type `R` under `name`. The stored id is `TypeId::of::<R>()`
    /// computed here on the host, so it matches the id the world stores `R` under
    /// (the same `TypeId` a `ScriptCtx::resource::<R>()` call resolves).
    pub fn register<R: Resource>(&mut self, name: impl Into<String>) {
        self.by_name.insert(name.into(), TypeId::of::<R>());
    }

    /// Resolve a declared resource `name` to its [`TypeId`], or `None` if the name
    /// is not in the allowlist.
    pub fn resolve(&self, name: &str) -> Option<TypeId> {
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
}

impl AccessAxis {
    /// The `#[script(access(..))]` keyword for this axis.
    pub fn label(self) -> &'static str {
        match self {
            Self::ComponentRead => "read",
            Self::ComponentWrite => "write",
            Self::ResourceRead => "resource_read",
            Self::ResourceWrite => "resource_write",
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
    resources: &ResourceAccessRegistry,
) -> Result<(), AccessResolveError> {
    // Stage every resolution while borrowing the registry immutably, so the first
    // failure returns before any entry is touched (all-or-nothing).
    let mut resolved: Vec<(crate::ScriptTypeId, Access)> = Vec::new();
    for entry in registry.iter() {
        if entry.is_exclusive() || entry.resolved_access().is_some() {
            continue;
        }
        let access = resolve_entry(entry, world, resources)?;
        resolved.push((entry.type_id(), access));
    }
    for (id, access) in resolved {
        registry
            .assign_resolved_access(id, access)
            .expect("script type was iterated from this registry");
    }
    Ok(())
}

/// Resolve one non-exclusive script entry's four declared name lists into an
/// [`Access`], applying the self-access rule and read/write-conflict checks.
fn resolve_entry(
    entry: &crate::registry::ScriptTypeEntry,
    world: &World,
    resources: &ResourceAccessRegistry,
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
            })?;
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
            })?;
        if res_read_ids.contains(&tid) {
            return Err(AccessResolveError::ResourceReadWriteConflict {
                script: script.to_owned(),
                name: name.clone(),
            });
        }
        res_write_ids.insert(tid);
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

#[cfg(test)]
#[path = "access/tests.rs"]
mod tests;
