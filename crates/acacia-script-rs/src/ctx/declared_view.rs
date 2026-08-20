//! The declared-access world view.
//!
//! [`DeclaredView`] is the non-exclusive arm of [`CtxWorld`](super::CtxWorld):
//! a [`WorldAccess`] paired with the script's declared [`Access`], which gates
//! every reach so nothing outside the declaration is ever touched. Each
//! `require_*` here raises the designed [`Violation`] diagnostic rather than
//! returning an error, because an undeclared reach is a programming mistake in
//! the script, not a runtime condition it can handle.

use std::any::TypeId;

use acacia_ecs::{Access, ComponentTypeId, Entity, Name, World, WorldAccess};

use crate::mask::Callback;

use super::violation::Violation;

/// A narrowed, declared-access world view: a [`WorldAccess`] paired with the
/// script's declared [`Access`], which gates every reach so nothing outside the
/// declaration is ever touched. It also carries the identity a designed
/// [`Violation`] diagnostic needs - the script's type name, the running callback,
/// and the instance's entity.
#[derive(Clone, Copy)]
pub(super) struct DeclaredView {
    pub(super) world: *const World,
    pub(super) access: *const Access,
    /// The script instance's entity, for the diagnostic's "on Entity(..)".
    pub(super) entity: Entity,
    /// The script's type name (e.g. `test_game::Mover`), for the diagnostic.
    pub(super) script_name: *const str,
    /// The callback currently running, for the diagnostic.
    pub(super) callback: Callback,
}

impl DeclaredView {
    /// The declared access the scheduler is enforcing for this script.
    ///
    /// # Safety contract
    ///
    /// Relies on the [`ScriptCtx`](ScriptCtx#safety-invariant) invariant that
    /// `access` points to a live `Access` for as long as the view is reachable.
    pub(super) fn access(&self) -> &Access {
        unsafe { &*self.access }
    }

    /// The script's type name, for diagnostics.
    ///
    /// # Safety contract
    ///
    /// Relies on the same invariant: `script_name` points to a live `str` for as
    /// long as the view is reachable (the runner passes `&self.name`).
    pub(super) fn script_name(&self) -> &str {
        unsafe { &*self.script_name }
    }

    /// Raise the one designed declared-access violation diagnostic for `op`.
    /// Naming the script, callback, entity, exact operation, the undeclared
    /// component/resource, and the precise `#[script(access(..))]` clause that
    /// would permit it. This is a `panic!`, caught per-callback by
    /// [`invoke_callback_declared`](crate::invoke) exactly like any script panic.
    pub(super) fn violation(&self, op: Violation<'_>) -> ! {
        let script = self.script_name();
        let callback = self.callback.trait_name();
        let entity = self.entity;
        let (attempt, clause) = op.describe();
        panic!(
            "declared Rust script `{script}` tried to {attempt} in {callback} on {entity:?}, but \
             its `#[script(access(..))]` does not declare it; add `{clause}` to the access list \
             on `{script}`",
        );
    }

    /// Raise the designed diagnostic for a whole-world structural operation `op`
    /// that has no sound declared form, appending `guidance` on where to move it.
    pub(super) fn structural_violation(&self, op: &str, guidance: &str) -> ! {
        let script = self.script_name();
        let callback = self.callback.trait_name();
        let entity = self.entity;
        panic!(
            "declared Rust script `{script}` called `{op}` in {callback} on {entity:?}, which has \
             no sound declared-access form; {guidance}",
        );
    }

    /// Enforce that component `id` (named `name`) is declared readable (a read, or
    /// the stronger write), raising the designed violation otherwise.
    pub(super) fn require_readable(&self, id: ComponentTypeId, name: &str) {
        let access = self.access();
        if !(access.component_reads().contains(&id) || access.component_writes().contains(&id)) {
            self.violation(Violation::ComponentRead(name));
        }
    }

    /// Enforce that component `id` (named `name`) is declared writable, raising
    /// the designed violation otherwise.
    pub(super) fn require_writable(&self, id: ComponentTypeId, name: &str) {
        if !self.access().component_writes().contains(&id) {
            self.violation(Violation::ComponentWrite(name));
        }
    }

    /// Enforce that resource `tid` (named `name`) is declared readable, raising
    /// the designed violation otherwise.
    pub(super) fn require_resource_read(&self, tid: TypeId, name: &str) {
        let access = self.access();
        if !(access.resource_reads().contains(&tid) || access.resource_writes().contains(&tid)) {
            self.violation(Violation::ResourceRead(name));
        }
    }

    /// Enforce that resource `tid` (named `name`) is declared writable, raising
    /// the designed violation otherwise.
    pub(super) fn require_resource_write(&self, tid: TypeId, name: &str) {
        if !self.access().resource_writes().contains(&tid) {
            self.violation(Violation::ResourceWrite(name));
        }
    }

    /// Enforce that event stream `tid` (named `name`) is declared readable,
    /// raising the designed violation otherwise. There is no write axis to fall
    /// back on: reads are the only event access a script has.
    pub(super) fn require_event_read(&self, tid: TypeId, name: &str) {
        if !self.access().event_reads().contains(&tid) {
            self.violation(Violation::EventRead(name));
        }
    }

    /// The first live entity whose `Name` (column `id`) equals `name`, ascending
    /// by entity index - the declared-arm form of [`ScriptCtx::find_node`],
    /// equivalent to the exclusive arm's `all_entities` scan.
    ///
    /// Sound because: the runner widens the node's access with
    /// `world_structural_allocation_read` and `entity_allocator_read`, so no table
    /// moves and liveness is serialized against structural writers; reading the
    /// `Name` column requires `read(Name)`, enforced up front (else the designed
    /// violation names `Name`). Scanning the `Name`-bearing tables and taking the
    /// smallest-index match reproduces the exclusive `all_entities().find(..)`
    /// order exactly.
    ///
    /// # Safety
    ///
    /// `self.world` points to the live world and `id` is the host `Name` column.
    pub(super) unsafe fn find_named(&self, id: ComponentTypeId, name: &str) -> Option<Entity> {
        self.require_readable(id, "Name");
        // SAFETY: `world_structural_allocation_read` is declared (widened by the
        // runner), so the archetype set is immutable for this parallel window.
        unsafe {
            WorldAccess::with_raw(self.world, |cell| {
                let archetypes = cell.archetypes();
                let mut best: Option<Entity> = None;
                for table in archetypes.tables_iter() {
                    if !table.has_component(id) {
                        continue;
                    }
                    for &entity in table.entities() {
                        let is_match = cell
                            .get_component_ptr_by_id(entity, id)
                            .is_some_and(|ptr| (*ptr.cast::<Name>()).0.as_str() == name);
                        if is_match && best.is_none_or(|b| entity.index() < b.index()) {
                            best = Some(entity);
                        }
                    }
                }
                best
            })
        }
    }
}
