//! The per-callback script context.
//!
//! [`ScriptCtx`] is the single argument threaded through every lifecycle
//! callback and the whole surface a script programs the world through. It
//! carries four things a script always has - its own [`Entity`] and the frame /
//! fixed / elapsed timing - plus typed access to:
//!
//! - **Components** ([`components`]): [`get`](ScriptCtx::get) /
//!   [`get_mut`](ScriptCtx::get_mut) / [`has`](ScriptCtx::has) on the script's
//!   own node, and [`get_on`](ScriptCtx::get_on) /
//!   [`get_on_mut`](ScriptCtx::get_on_mut) on any node. Uniform over engine
//!   components and Rust script structs. There is deliberately **no**
//!   `insert`/`remove`: runtime component-attach is forbidden (prototypes only).
//! - **Resources** ([`resources`]): generic
//!   [`resource`](ScriptCtx::resource) / [`resource_mut`](ScriptCtx::resource_mut),
//!   resolved through the host's resource-name seam (see [`ResourceIds`]). Input,
//!   audio, time, ... are plain resources reached through these two generics;
//!   there are no domain service methods.
//! - **Events** ([`events`]): generic [`events`](ScriptCtx::events), a typed
//!   *read* of one engine event stream - collisions, triggers, and whatever else
//!   the host exposes. Polled from inside an ordinary callback rather than
//!   delivered through a callback of its own, so the lifecycle stays the eight
//!   the C# model has.
//! - **Hierarchy** ([`hierarchy`]): [`parent`](ScriptCtx::parent),
//!   [`children`](ScriptCtx::children), [`find_node`](ScriptCtx::find_node),
//!   [`is_alive`](ScriptCtx::is_alive).
//! - **Structural commands** ([`commands`]): [`instantiate`](ScriptCtx::instantiate),
//!   [`set_parent`](ScriptCtx::set_parent), [`destroy`](ScriptCtx::destroy),
//!   [`destroy_delayed`](ScriptCtx::destroy_delayed),
//!   [`set_enabled`](ScriptCtx::set_enabled). Every one rides the *same*
//!   deferred command queue the managed C# packets use. Alongside them sits
//!   [`set_script_enabled`](ScriptCtx::set_script_enabled), which is *not* a
//!   world mutation at all but a flip of this instance's own lifecycle bit (see
//!   [`crate::lifecycle`]) - the mirror of the managed `Script.enabled`.
//!
//! The time types match the engine's authoritative
//! [`acacia_scripting_core::time::TimeResource`] exactly: `delta_time` and
//! `fixed_delta_time` are `f32` seconds, `elapsed` is `f64` seconds.

mod commands;
mod components;
mod events;
mod hierarchy;
mod resolve;
mod resources;
mod violation;

#[cfg(test)]
mod tests;

use core::ffi::c_void;
use std::any::TypeId;

use acacia_ecs::{
    Access, Component, ComponentRegistry, ComponentTypeId, Entity, Name, Resource, UnsafeWorldCell,
    World,
};

use crate::access::resource_name;
use crate::mask::Callback;

use violation::{Violation, INSTANTIATE_GUIDANCE};

pub use resolve::{ComponentIds, EventIds, ResourceIds, ScriptSeams};

/// Context passed by reference into every lifecycle callback.
///
/// A `ScriptCtx` holds raw pointers to the [`World`] and to the host's identity
/// seams ([`ScriptSeams`]) rather than references, because it
/// crosses the plugin ABI boundary as an opaque `*mut ScriptCtx` (see
/// [`crate::abi::CallbackThunk`]) and so must be a non-generic, lifetime-free
/// type. Fields are private; read the identity/time through the accessors and
/// the world through the typed methods on this type.
///
/// # World views: exclusive vs declared
///
/// A `ScriptCtx` reaches the world through one of two internal views
/// ([`CtxWorld`]):
///
/// - **Exclusive** - a `*mut World` the context borrows *exclusively*. Every
///   field of the world is reachable. This is what the attach pass, the
///   teardown observer, and the world-exclusive stage runners hand a script.
/// - **Declared** - a narrowed [`UnsafeWorldCell`] plus the script's declared
///   [`Access`]. Only the components, resources and event streams the script
///   declared (plus its own column) are reachable; the scheduler runs such a
///   script concurrently with any non-conflicting system, so reaching
///   *undeclared* data would alias another worker. The declared arm therefore has
///   no path to undeclared data: an out-of-view access raises a **designed
///   violation diagnostic** ([`Violation`]) naming the script, callback, entity,
///   exact operation and the undeclared datum, with the precise
///   `#[script(access(..))]` clause that would permit it. The diagnostic is a
///   `panic!`, caught by the runner's per-callback isolation (the C#-exception
///   parity model), so a violation degrades to "this callback skipped", never UB.
///
/// Almost the whole surface is available to a declared script over that narrowed
/// view - component get/get_mut/has/get_on/get_on_mut (gated by the declared
/// read/write), resource/resource_mut (gated), events (gated), the deferred
/// structural commands
/// (`set_parent`/`destroy`/`destroy_delayed`/`set_enabled`), and the hierarchy
/// and lookup queries (`parent`/`children`/`is_alive`/`find_node`/`resolve_node`)
/// which read through the runner's already-widened structural / allocator reads.
/// The single operation with **no** sound declared form is
/// [`instantiate`](ScriptCtx::instantiate): reserving an entity is an immediate
/// allocator write that cannot run concurrently with other declared scripts, so
/// it raises a designed structural violation pointing the author at a
/// world-exclusive callback. See each method for its per-arm decision.
///
/// # Safety invariant
///
/// A `ScriptCtx` is only ever constructed by the host dispatcher (via
/// [`ScriptCtx::new`] or [`ScriptCtx::new_declared`]) and is handed to a
/// callback as a `&mut ScriptCtx` that does not outlive the world borrow it was
/// built from. For the whole time any `&ScriptCtx` / `&mut ScriptCtx` is
/// reachable:
///
/// - the exclusive arm's `world` points to one live `World`, borrowed
///   *exclusively* through this context - no other live reference aliases it;
/// - the declared arm's `cell` wraps that same one live `World`, and `access`
///   points to a live [`Access`] the scheduler is currently enforcing, so every
///   projected borrow the cell hands back is disjoint from every concurrent
///   worker;
/// - `seams` points to one live `ScriptSeams`, mutated only through its
///   resolvers' own interior-mutability caches.
///
/// Every `unsafe` dereference in this module relies on exactly this contract.
pub struct ScriptCtx {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    world: CtxWorld,
    seams: *const ScriptSeams,
    /// The script column this context is dispatching *into*, i.e. which of the
    /// entity's script instances `&mut self` is. Set by the dispatcher through
    /// [`ScriptCtx::for_instance`], so a self-targeting operation
    /// ([`set_script_enabled`](ScriptCtx::set_script_enabled)) can name the
    /// instance. `None` on a context built outside a callback dispatch.
    self_cid: Option<ComponentTypeId>,
}

/// The world view a [`ScriptCtx`] carries. See the type docs.
#[derive(Clone, Copy)]
enum CtxWorld {
    /// Exclusive `&mut World` access (attach, teardown, exclusive runners).
    Exclusive(*mut World),
    /// A declared-access view: only declared data is reachable.
    Declared(DeclaredView),
}

/// A narrowed, declared-access world view: an `UnsafeWorldCell` paired with the
/// script's declared [`Access`], which gates every reach so nothing outside the
/// declaration is ever touched. It also carries the identity a designed
/// [`Violation`] diagnostic needs - the script's type name, the running callback,
/// and the instance's entity.
#[derive(Clone, Copy)]
struct DeclaredView {
    cell: UnsafeWorldCell<'static>,
    access: *const Access,
    /// The script instance's entity, for the diagnostic's "on Entity(..)".
    entity: Entity,
    /// The script's type name (e.g. `test_game::Mover`), for the diagnostic.
    script_name: *const str,
    /// The callback currently running, for the diagnostic.
    callback: Callback,
}

impl DeclaredView {
    /// The declared access the scheduler is enforcing for this script.
    ///
    /// # Safety contract
    ///
    /// Relies on the [`ScriptCtx`](ScriptCtx#safety-invariant) invariant that
    /// `access` points to a live `Access` for as long as the view is reachable.
    fn access(&self) -> &Access {
        unsafe { &*self.access }
    }

    /// The script's type name, for diagnostics.
    ///
    /// # Safety contract
    ///
    /// Relies on the same invariant: `script_name` points to a live `str` for as
    /// long as the view is reachable (the runner passes `&self.name`).
    fn script_name(&self) -> &str {
        unsafe { &*self.script_name }
    }

    /// Raise the one designed declared-access violation diagnostic for `op`.
    /// Naming the script, callback, entity, exact operation, the undeclared
    /// component/resource, and the precise `#[script(access(..))]` clause that
    /// would permit it. This is a `panic!`, caught per-callback by
    /// [`invoke_callback_declared`](crate::invoke) exactly like any script panic.
    fn violation(&self, op: Violation<'_>) -> ! {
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
    fn structural_violation(&self, op: &str, guidance: &str) -> ! {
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
    fn require_readable(&self, id: ComponentTypeId, name: &str) {
        let access = self.access();
        if !(access.component_reads().contains(&id) || access.component_writes().contains(&id)) {
            self.violation(Violation::ComponentRead(name));
        }
    }

    /// Enforce that component `id` (named `name`) is declared writable, raising
    /// the designed violation otherwise.
    fn require_writable(&self, id: ComponentTypeId, name: &str) {
        if !self.access().component_writes().contains(&id) {
            self.violation(Violation::ComponentWrite(name));
        }
    }

    /// Enforce that resource `tid` (named `name`) is declared readable, raising
    /// the designed violation otherwise.
    fn require_resource_read(&self, tid: TypeId, name: &str) {
        let access = self.access();
        if !(access.resource_reads().contains(&tid) || access.resource_writes().contains(&tid)) {
            self.violation(Violation::ResourceRead(name));
        }
    }

    /// Enforce that resource `tid` (named `name`) is declared writable, raising
    /// the designed violation otherwise.
    fn require_resource_write(&self, tid: TypeId, name: &str) {
        if !self.access().resource_writes().contains(&tid) {
            self.violation(Violation::ResourceWrite(name));
        }
    }

    /// Enforce that event stream `tid` (named `name`) is declared readable,
    /// raising the designed violation otherwise. There is no write axis to fall
    /// back on: reads are the only event access a script has.
    fn require_event_read(&self, tid: TypeId, name: &str) {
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
    /// `self.cell` wraps the live world and `id` is the host `Name` column.
    unsafe fn find_named(&self, id: ComponentTypeId, name: &str) -> Option<Entity> {
        self.require_readable(id, "Name");
        // SAFETY: `world_structural_allocation_read` is declared (widened by the
        // runner), so the archetype set is immutable for this parallel window.
        let archetypes = unsafe { self.cell.archetypes() };
        let mut best: Option<Entity> = None;
        for table in archetypes.tables_iter() {
            if !table.has_component(id) {
                continue;
            }
            for &entity in table.entities() {
                // SAFETY: `read(Name)` is declared (checked above); the projected
                // pointer addresses a live `Name` element for `entity` (the module
                // seam guarantees `id` is that column), valid while no structural
                // mutation runs (none does in this window).
                let is_match = unsafe { self.cell.get_component_ptr_by_id(entity, id) }
                    .is_some_and(|ptr| unsafe { (*ptr.cast::<Name>()).0.as_str() == name });
                if is_match && best.is_none_or(|b| entity.index() < b.index()) {
                    best = Some(entity);
                }
            }
        }
        best
    }
}

impl ScriptCtx {
    /// Build an **exclusive** context for `entity` with the given timing, over
    /// `world` and the host's identity `seams`.
    ///
    /// `delta_time` and `fixed_delta_time` are seconds (`f32`); `elapsed` is
    /// seconds since startup (`f64`) - the same shapes the engine's
    /// `TimeResource` carries. The returned context borrows neither argument at
    /// the type level (it stores raw pointers); the caller upholds the
    /// [type-level safety invariant](ScriptCtx#safety-invariant) that both
    /// outlive every use of the context and are not otherwise aliased.
    pub fn new(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        world: &mut World,
        seams: &ScriptSeams,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            world: CtxWorld::Exclusive(world as *mut World),
            seams: seams as *const ScriptSeams,
            self_cid: None,
        }
    }

    /// Build a **declared-access** context for `entity`: it may reach only the
    /// components and resources `access` declares (plus the script's own
    /// column). Any out-of-view access raises the designed [`Violation`]
    /// diagnostic - see the
    /// [world-view docs](ScriptCtx#world-views-exclusive-vs-declared). The
    /// `script_name` and `callback` are carried solely so that diagnostic can
    /// name the offending script and lifecycle callback.
    ///
    /// # Safety
    ///
    /// The caller (the declared parallel runner) upholds the
    /// [type-level invariant](ScriptCtx#safety-invariant): `cell` wraps a live
    /// `World`, `access` is the live `Access` the scheduler is enforcing for
    /// this dispatch, `script_name` is a live `str`, and `seams` is a live
    /// resolver pair - all outliving every use of the returned context, none
    /// otherwise aliased for its declared projection.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new_declared(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: UnsafeWorldCell<'_>,
        access: &Access,
        seams: &ScriptSeams,
        script_name: &str,
        callback: Callback,
    ) -> Self {
        // The cell and access are stored with erased lifetimes behind raw
        // pointers, exactly as `world`/`seams` are; the caller's invariant
        // keeps them live for the context's whole reachable life.
        let cell: UnsafeWorldCell<'static> = unsafe { UnsafeWorldCell::new_raw(cell.world_ptr()) };
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            world: CtxWorld::Declared(DeclaredView {
                cell,
                access: access as *const Access,
                entity,
                script_name: script_name as *const str,
                callback,
            }),
            seams: seams as *const ScriptSeams,
            self_cid: None,
        }
    }

    /// Name the script column this context dispatches into, enabling the
    /// self-targeting surface ([`set_script_enabled`](Self::set_script_enabled)).
    ///
    /// The dispatcher ([`crate::invoke`]) chains this onto every context it
    /// builds; a context constructed for anything else (a bare test context, say)
    /// leaves it unset, and the self-targeting surface panics rather than guess an
    /// instance.
    pub(crate) fn for_instance(mut self, cid: ComponentTypeId) -> Self {
        self.self_cid = Some(cid);
        self
    }

    /// The entity this script instance is attached to.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Seconds elapsed since the previous frame (variable timestep).
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }

    /// The fixed timestep in seconds, used by `fixed_update`.
    pub fn fixed_delta_time(&self) -> f32 {
        self.fixed_delta_time
    }

    /// Seconds elapsed since startup.
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    // ---- Private per-arm world helpers -----------------------------------
    //
    // These are visible to the `ctx` submodules (descendant modules see an
    // ancestor's private items) and are the *only* place the world is reached.
    // Each dispatches on the world view: the exclusive arm reaches the whole
    // world directly; the declared arm goes through the gated `UnsafeWorldCell`
    // projection, panicking on any undeclared reach.

    /// Reborrow the host identity seams.
    fn seams(&self) -> &ScriptSeams {
        // SAFETY: by the type-level invariant, `self.seams` is a valid, live
        // `ScriptSeams` for as long as `&self` is held.
        unsafe { &*self.seams }
    }

    /// Reborrow the host component-id resolver.
    fn ids(&self) -> &ComponentIds {
        self.seams().components()
    }

    /// The raw address of the world this context reaches, erased for the
    /// host-instantiated resource accessors (see [`ResourceIds`]).
    ///
    /// The declared arm deliberately goes through the cell's raw pointer rather
    /// than forming a `&World`: the accessor projects one resource slot, never
    /// the whole world, so no concurrent worker is aliased.
    fn world_addr(&self) -> *mut c_void {
        match self.world {
            CtxWorld::Exclusive(world) => world.cast::<c_void>(),
            CtxWorld::Declared(view) => view.cell.world_ptr().cast::<c_void>(),
        }
    }

    /// The host component registry, for name resolution, per world view.
    fn component_registry(&self) -> &ComponentRegistry {
        match self.world {
            // SAFETY: exclusive arm owns a live `&World` for `&self`'s duration.
            CtxWorld::Exclusive(world) => unsafe { (*world).component_registry() },
            // SAFETY: the registry is immutable during a parallel window; the
            // declared arm's cell wraps the live world.
            CtxWorld::Declared(view) => unsafe { view.cell.component_registry() },
        }
    }

    /// Resolve `T`'s host-issued component id by name (cached per type). The one
    /// identity seam; never `ComponentTypeId::of::<T>()` (see [`ComponentIds`]).
    /// Name resolution scans an immutable registry and so is allowed in either
    /// arm - it reveals no data, only ids.
    fn resolve<T: Component>(&self) -> Option<ComponentTypeId> {
        self.ids().resolve_in::<T>(self.component_registry())
    }

    fn assert_not_self_row(&self, node: Entity, id: ComponentTypeId, name: &str) {
        if node == self.entity && self.self_cid == Some(id) {
            panic!(
                "script callback cannot access its own `{name}` component through ScriptCtx; use callback `self` instead"
            );
        }
    }

    /// The declared view if this context is access-carrying, else `None` (the
    /// exclusive arm). Lets the structural-command and hierarchy submodules take a
    /// declared-specific path - a designed violation, or a gated projection -
    /// without reaching into [`CtxWorld`] themselves.
    fn declared_view(&self) -> Option<DeclaredView> {
        match self.world {
            CtxWorld::Exclusive(_) => None,
            CtxWorld::Declared(view) => Some(view),
        }
    }

    /// Shared raw pointer to component `id` (named `name`) on `node`, gated by the
    /// declared access in the declared arm (an undeclared read raises the designed
    /// [`Violation`] naming `name`).
    fn component_ptr(&self, node: Entity, id: ComponentTypeId, name: &str) -> Option<*const u8> {
        self.assert_not_self_row(node, id, name);
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_component_ptr_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_readable(id, name);
                // SAFETY: read is declared (checked above), the scheduler
                // serializes any writer of `id`, and the cell wraps the live
                // world; the projection forms no `&World`.
                unsafe { view.cell.get_component_ptr_by_id(node, id) }
            }
        }
    }

    /// Exclusive raw pointer to component `id` (named `name`) on `node`, gated by
    /// the declared access in the declared arm (an undeclared write raises the
    /// designed [`Violation`] naming `name`).
    fn component_ptr_mut(
        &mut self,
        node: Entity,
        id: ComponentTypeId,
        name: &str,
    ) -> Option<*mut u8> {
        self.assert_not_self_row(node, id, name);
        match self.world {
            // SAFETY: `&mut self` grants the unique world access the exclusive
            // `get_component_ptr_mut_by_id` demands.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_component_ptr_mut_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_writable(id, name);
                // SAFETY: write is declared (checked above); the scheduler makes
                // this the unique writer of `id`, so the projected `*mut` aliases
                // nothing another non-conflicting worker can reach.
                unsafe { view.cell.get_component_ptr_mut_by_id(node, id) }
            }
        }
    }

    /// Whether `node` carries component `id` (named `name`), gated in the declared
    /// arm. Presence is derived from the archetype membership, which the module
    /// seam treats as a read of `id`'s column - so a declared script must declare
    /// `read(name)`; otherwise the designed [`Violation`] naming `name` is raised.
    fn has_component(&self, node: Entity, id: ComponentTypeId, name: &str) -> bool {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).has_component_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_readable(id, name);
                // SAFETY: read is declared; cell wraps the live world.
                unsafe { view.cell.has_component_by_id(node, id) }
            }
        }
    }

    /// Shared access to resource `T`, gated in the declared arm (an undeclared
    /// read raises the designed [`Violation`] naming `T`).
    ///
    /// `T` is resolved through the host's resource seam - canonical name ->
    /// [`ResourceAccessor`](crate::ResourceAccessor) -> host accessor - and never
    /// through `world.get_resource::<T>()`, whose `TypeId::of::<T>()` would be
    /// plugin-local and miss (see [`ResourceIds`]). `None` when the host has not
    /// exposed `T` at all, or when it is exposed but absent from the world.
    fn resource_ref<T: Resource>(&self) -> Option<&T> {
        let accessor = self.seams().resources().resolve::<T>()?;
        if let CtxWorld::Declared(view) = self.world {
            // The gate compares the *host* id the seam issued against the
            // resolved `Access`, which is keyed by host ids too.
            view.require_resource_read(accessor.type_id(), resource_name::<T>());
        }
        // SAFETY: the exclusive arm owns the world for `&self`; the declared arm
        // has the read declared (checked above), so the scheduler serializes any
        // writer of `T`. `world_addr` addresses the one live world either way,
        // and the host accessor projects exactly `T`'s slot.
        let ptr = unsafe { (accessor.read_fn())(self.world_addr()) }?;
        // SAFETY: the accessor returns the address of a live `T` in the world's
        // resource map; host and plugin build `T` from the same source, so the
        // layout is identical (see `ResourceAccessor`).
        Some(unsafe { &*ptr.as_ptr().cast::<T>() })
    }

    /// Exclusive access to resource `T`, gated in the declared arm (an undeclared
    /// write raises the designed [`Violation`] naming `T`). Resolved through the
    /// same host seam as [`resource_ref`](Self::resource_ref).
    fn resource_mut_ref<T: Resource>(&mut self) -> Option<&mut T> {
        let accessor = self.seams().resources().resolve::<T>()?;
        if let CtxWorld::Declared(view) = self.world {
            view.require_resource_write(accessor.type_id(), resource_name::<T>());
        }
        // SAFETY: `&mut self` grants the exclusive arm unique world access; the
        // declared arm has the write declared (checked above), making this the
        // unique accessor of `T` for the parallel window.
        let ptr = unsafe { (accessor.write_fn())(self.world_addr()) }?;
        // SAFETY: as in `resource_ref`, plus the uniqueness established above.
        Some(unsafe { &mut *ptr.as_ptr().cast::<T>() })
    }

    /// Whether `node` is a currently-live entity, per world view.
    fn node_is_alive(&self, node: Entity) -> bool {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).is_alive(node) },
            // SAFETY: the declared node declares entity-allocator read, which the
            // scheduler serializes against any allocator writer, so reading the
            // allocator field through the cell is sound.
            CtxWorld::Declared(view) => unsafe { view.cell.is_alive(node) },
        }
    }

    /// The whole world as a shared borrow, for operations that inspect
    /// world-global state (name/id lookups). Every declared caller now has a
    /// gated declared form, so the declared arm here is a designed-violation
    /// fallback only.
    fn whole_world_ref(&self, op: &str) -> &World {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { &*world },
            CtxWorld::Declared(view) => view.structural_violation(
                op,
                "it needs whole-world access with no sound declared form; use the gated declared \
                 query instead, or run this from a world-exclusive callback.",
            ),
        }
    }

    /// The whole world as an exclusive borrow, for structural operations that
    /// mutate world-global state immediately. Structural commands from a declared
    /// script are instead deferred to the flush barrier, so the declared arm here
    /// is a designed-violation fallback only.
    fn whole_world_mut(&mut self, op: &str) -> &mut World {
        match self.world {
            // SAFETY: `&mut self` grants unique world access.
            CtxWorld::Exclusive(world) => unsafe { &mut *world },
            CtxWorld::Declared(view) => view.structural_violation(
                op,
                "it mutates the whole world immediately, which cannot run concurrently with other \
                 declared scripts; defer it via a structural command, or run it from a \
                 world-exclusive callback.",
            ),
        }
    }
}
