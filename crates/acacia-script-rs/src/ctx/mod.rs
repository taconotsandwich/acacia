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
//! - **Assets** ([`assets`]): load and read assets through [`AssetHandle`].
//!
//! The time types match the engine's authoritative
//! [`acacia_scripting_core::time::TimeResource`] exactly: `delta_time` and
//! `fixed_delta_time` are `f32` seconds, `elapsed` is `f64` seconds.

mod assets;
mod commands;
mod components;
mod declared_view;
mod events;
mod hierarchy;
mod resolve;
mod resources;
mod violation;

#[cfg(test)]
#[path = "../tests/ctx/mod.rs"]
mod tests;

use core::cell::Cell;

use acacia_ecs::{
    Access, Borrow, BorrowMut, Component, ComponentRegistry, ComponentTypeId, Entity, Resource,
    World, WorldAccess,
};

use crate::access::{read_component, read_resource, resource_name, write_resource};
use crate::live::{Live, LiveRow};
use crate::mask::Callback;

use declared_view::DeclaredView;
use violation::INSTANTIATE_GUIDANCE;

pub use assets::{AssetError, AssetHandle, AssetSeam, AssetState};
pub use commands::CommandSeam;
pub use events::EventStream;
pub use resolve::{ComponentIds, EventIds, ResourceIds, ScriptSeams};

/// Context passed by reference into every lifecycle callback.
///
/// A `ScriptCtx` holds lifetime-erased handles ([`Live`]) to the [`World`] and
/// to the host's identity seams ([`ScriptSeams`]) rather than references,
/// because it crosses the plugin ABI boundary as an opaque `*mut ScriptCtx`
/// (see [`crate::abi::CallbackThunk`]) and so must be a non-generic,
/// lifetime-free type. Fields are private; read the identity/time through the
/// accessors and the world through the typed methods on this type.
///
/// # World views: exclusive vs declared
///
/// A `ScriptCtx` reaches the world through one of two internal views
/// ([`CtxWorld`]):
///
/// - **Exclusive** - a handle to the world carrying the *shared* provenance of
///   the dispatcher's [`WorldAccess`]. Every field of the world is reachable, and
///   the dispatcher - the attach pass, the teardown observer, a world-exclusive
///   stage runner - holds `&mut World` at the type level, so nothing else
///   touches the world while the callback runs. The pointer is deliberately
///   not a unique one: the dispatcher derives the script's instance pointer
///   from that same `WorldAccess`, and a unique world reborrow taken between
///   the two would invalidate the instance pointer under the aliasing model.
///   Writes go through the ECS's own cells (a column's or a resource slot's
///   `BorrowCell`, the atomic change trackers), never through the world handle
///   itself.
/// - **Declared** - a narrowed [`WorldAccess`] plus the script's declared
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
/// - the exclusive arm's `world` points to one live `World` that the
///   dispatcher holds `&mut World` to at the type level, so no code outside
///   the callback reaches the world while the context is live; the pointer
///   itself is shared provenance, and so is every projection derived from it;
/// - the declared arm's `cell` wraps that same one live `World`, and `access`
///   points to a live [`Access`] the scheduler is currently enforcing, so every
///   projected borrow the cell hands back is disjoint from every concurrent
///   worker;
/// - `seams` points to one live `ScriptSeams`, mutated only through its
///   resolvers' own interior-mutability caches.
///
/// Every reborrow this module takes out of a stored handle relies on exactly
/// this contract, and so does the component row the context parks while a
/// script holds a `&mut` to it: the row's guard is released before the
/// dispatcher regains the world, because the context is dropped first.
pub struct ScriptCtx {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    world: CtxWorld,
    seams: Live<ScriptSeams>,
    /// The component row this context is currently holding exclusively, if any:
    /// the write guard behind the `&mut T` the last
    /// [`get_mut`](Self::get_mut) / [`get_on_mut`](Self::get_on_mut) handed
    /// out. Parked here rather than dropped so the borrow the ECS checked is
    /// still held while the script writes through it. Released by the next
    /// component reach and, at the latest, when the context drops.
    held: Cell<Option<LiveRow>>,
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
    /// Exclusive dispatch (attach, teardown, exclusive runners): the whole
    /// world is reachable, through the shared provenance of the dispatcher's
    /// [`WorldAccess`] rather than a unique pointer.
    Exclusive(Live<World>),
    /// A declared-access view: only declared data is reachable.
    Declared(DeclaredView),
}

impl ScriptCtx {
    /// Build an **exclusive** context for `entity` with the given timing, over
    /// the world `cell` reaches and the host's identity `seams`.
    ///
    /// `delta_time` and `fixed_delta_time` are seconds (`f32`); `elapsed` is
    /// seconds since startup (`f64`) - the same shapes the engine's
    /// `TimeResource` carries. `cell` is a *shared* capability on purpose: the
    /// context keeps only its world pointer and claims no unique borrow, which
    /// is what keeps the dispatcher's instance pointer - derived from the same
    /// `WorldAccess` - valid for the callback's whole life. The returned
    /// context borrows neither argument at the type level (it stores raw
    /// pointers); the caller upholds the
    /// [type-level safety invariant](ScriptCtx#safety-invariant) that both
    /// outlive every use of the context and that nothing else reaches the
    /// world meanwhile.
    pub fn new(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: WorldAccess<'_>,
        seams: &ScriptSeams,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            world: CtxWorld::Exclusive(Live::new(cell.world())),
            seams: Live::new(seams),
            held: Cell::new(None),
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
    /// # Context invariant
    ///
    /// The caller (the declared parallel runner) upholds the
    /// [type-level invariant](ScriptCtx#safety-invariant): `cell` wraps a live
    /// `World`, `access` is the live `Access` the scheduler is enforcing for
    /// this dispatch, `script_name` is a live `str`, and `seams` is a live
    /// resolver pair - all outliving every use of the returned context, none
    /// otherwise aliased for its declared projection.
    #[allow(clippy::too_many_arguments)]
    pub fn new_declared(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: WorldAccess<'_>,
        access: &Access,
        seams: &ScriptSeams,
        script_name: &str,
        callback: Callback,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            world: CtxWorld::Declared(DeclaredView {
                world: Live::new(cell.world()),
                access: Live::new(access),
                entity,
                script_name: Live::new(script_name),
                callback,
            }),
            seams: Live::new(seams),
            held: Cell::new(None),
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
    // Each gates on the world view where the declared arm needs it (panicking
    // on any undeclared reach), then projects through `world_access`, the one
    // shared `WorldAccess` both arms reach the world by.

    /// Reborrow the host identity seams.
    fn seams(&self) -> &ScriptSeams {
        self.seams.get()
    }

    /// Reborrow the host component-id resolver.
    fn ids(&self) -> &ComponentIds {
        self.seams().components()
    }

    /// The world this context was built over, in either arm: the one place the
    /// stored handle becomes a reference again. Shared on purpose - the
    /// exclusive arm's dispatcher keeps everything else out of the world for
    /// the callback's duration, and the declared arm's scheduler keeps the
    /// world alive across the dispatch, but neither hands this context a unique
    /// borrow.
    fn world_ref(&self) -> &World {
        match self.world {
            CtxWorld::Exclusive(world) => world.get(),
            CtxWorld::Declared(view) => view.world.get(),
        }
    }

    /// The shared world capability this context reaches the world through, in
    /// either arm. Every world helper projects through it, and `WorldAccess`'s
    /// component and resource accessors hand back *guards*, so a borrow taken
    /// here is checked by the ECS's own cells for as long as it is held.
    fn world_access(&self) -> WorldAccess<'_> {
        WorldAccess::from_shared(self.world_ref())
    }

    /// The host component registry, for name resolution, per world view.
    /// Component registration never runs during callback dispatch, so the
    /// registry is stable for the context's whole life.
    fn component_registry(&self) -> &ComponentRegistry {
        self.world_access().component_registry()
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

    /// Let go of the component row this context is holding, if any.
    ///
    /// Every reach that takes a fresh component borrow calls this first,
    /// because the row it is about to borrow may live in the *same* column as
    /// the parked one and the cell would refuse that overlap. Releasing here is
    /// sound rather than a way to pull a row out from under a script: a `&mut
    /// T` handed out by [`component_mut_ref`](Self::component_mut_ref) keeps
    /// `*self` exclusively borrowed for its whole life, so no path taking
    /// `&self` - this one included - can run while one is alive.
    fn release_component_borrow(&self) {
        self.held.take();
    }

    /// Shared scoped borrow of component `id` (named `name`) on `node`, gated by
    /// the declared access in the declared arm (an undeclared read raises the
    /// designed [`Violation`] naming `name`).
    ///
    /// The guard holds `id`'s column read-borrowed for as long as the caller
    /// keeps it and cannot outlive `&self`, so the projection is covered by the
    /// ECS's own cell for every read through it.
    fn component_ref<T: 'static>(
        &self,
        node: Entity,
        id: ComponentTypeId,
        name: &str,
    ) -> Option<Borrow<'_, T>> {
        self.assert_not_self_row(node, id, name);
        if let CtxWorld::Declared(view) = self.world {
            // An undeclared read is refused before the column is touched; a
            // declared one is serialized against any writer of `id` by the
            // scheduler. The exclusive arm owns every column.
            view.require_readable(id, name);
        }
        self.release_component_borrow();
        read_component::<T>(self.world_access(), node, id)
    }

    /// Exclusive scoped borrow of component `id` (named `name`) on `node`, gated
    /// by the declared access in the declared arm (an undeclared write raises the
    /// designed [`Violation`] naming `name`).
    ///
    /// The row's write guard is parked in this context ([`held`](Self#structfield.held))
    /// and the returned `&mut T` borrows it, so the column stays exclusively
    /// borrowed for the whole write and any overlapping borrow of it raises the
    /// cell's designed panic. The reference keeps `*self` exclusively borrowed,
    /// which is what stops the parked guard being released while it lives.
    fn component_mut_ref<T: 'static>(
        &mut self,
        node: Entity,
        id: ComponentTypeId,
        name: &str,
    ) -> Option<&mut T> {
        self.assert_not_self_row(node, id, name);
        self.release_component_borrow();
        let row = match self.world {
            // Exclusive dispatch owns every column, so no declaration gates the
            // borrow; taking it still marks the row changed and refuses a
            // column some other caller is holding.
            CtxWorld::Exclusive(_) => self
                .world_access()
                .component_row_mut_by_id_unasserted(node, id),
            CtxWorld::Declared(view) => {
                view.require_writable(id, name);
                // The write is declared, so the scheduler makes this the unique
                // writer of `id`: the borrow aliases nothing another
                // non-conflicting worker can reach.
                self.world_access().component_row_mut_by_id(node, id)
            }
        }?;
        // Parking drops the row's tie to the world borrow taken above, which is
        // what lets the guard be stored in this lifetime-free context.
        let parked = LiveRow::park(row);
        Some(self.held.get_mut().insert(parked).value_mut::<T>())
    }

    /// Whether `node` carries component `id` (named `name`), gated in the declared
    /// arm. Presence is derived from the archetype membership, which the module
    /// seam treats as a read of `id`'s column - so a declared script must declare
    /// `read(name)`; otherwise the designed [`Violation`] naming `name` is raised.
    fn has_component(&self, node: Entity, id: ComponentTypeId, name: &str) -> bool {
        if let CtxWorld::Declared(view) = self.world {
            view.require_readable(id, name);
        }
        self.world_access().has_component_by_id(node, id)
    }

    /// Shared access to resource `T`, gated in the declared arm (an undeclared
    /// read raises the designed [`Violation`] naming `T`).
    ///
    /// `T`'s name is checked against the host's resource seam - canonical name
    /// -> [`ResourceAccessor`](crate::ResourceAccessor) - so only a resource the
    /// host exposes to scripts resolves, and the declared gate compares the
    /// *host* id the seam issued (see [`ResourceIds`]). The value itself comes
    /// back from [`read_resource`], as a guard borrowed out of the world view
    /// this context reaches: it holds `T`'s slot read-locked for as long as the
    /// caller keeps it, and cannot outlive `&self`. `None` when the host has not
    /// exposed `T` at all, or when it is exposed but absent from the world.
    fn resource_ref<T: Resource>(&self) -> Option<Borrow<'_, T>> {
        let accessor = self.seams().resources().resolve::<T>()?;
        if let CtxWorld::Declared(view) = self.world {
            // The gate compares the *host* id the seam issued against the
            // resolved `Access`, which is keyed by host ids too.
            view.require_resource_read(accessor.type_id(), resource_name::<T>());
        }
        read_resource::<T>(self.world_access())
    }

    /// Exclusive access to resource `T`, gated in the declared arm (an undeclared
    /// write raises the designed [`Violation`] naming `T`). Resolved through the
    /// same host seam as [`resource_ref`](Self::resource_ref), and handed back as
    /// [`write_resource`]'s exclusive guard, which holds `T`'s slot for the whole
    /// write.
    fn resource_mut_ref<T: Resource>(&mut self) -> Option<BorrowMut<'_, T>> {
        let accessor = self.seams().resources().resolve::<T>()?;
        if let CtxWorld::Declared(view) = self.world {
            view.require_resource_write(accessor.type_id(), resource_name::<T>());
        }
        write_resource::<T>(self.world_access())
    }

    /// Exclusive access to the lifecycle side table, handed back as the live
    /// `BorrowCell` guard rather than a reference mapped out of it.
    ///
    /// The guard is what makes the projection exclusive: it holds the slot's
    /// lock for as long as the caller holds the return value, so a second
    /// exclusive borrow of `NativeScriptStates` taken while the write is in
    /// flight raises the cell's designed `already borrowed` panic. Returning
    /// `&mut NativeScriptStates` cannot do that - the guard would drop at the
    /// end of this function and leave the reference covered by no lock at all.
    fn native_script_states_mut(
        &mut self,
    ) -> Option<BorrowMut<'_, crate::lifecycle::NativeScriptStates>> {
        // The guard borrows `self`, so the world outlives it.
        self.world_access()
            .resources()
            .borrow_mut::<crate::lifecycle::NativeScriptStates>()
    }

    /// Whether `node` is a currently-live entity, per world view. The exclusive
    /// arm owns the entity allocator; a declared node declares the allocator
    /// read, which the scheduler serializes against any allocator writer.
    fn node_is_alive(&self, node: Entity) -> bool {
        self.world_access().is_alive(node)
    }
}
