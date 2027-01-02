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
//!   and [`resources_mut`](ScriptCtx::resources_mut) for several at once,
//!   resolved through the host's resource-name seam (see [`ResourceIds`]). Input,
//!   audio, time, ... are plain resources reached through these generics;
//!   there are no domain service methods.
//! - **Events** ([`events`]): [`Events::read`], a typed read of one engine
//!   event stream - collisions, triggers, and whatever else the host exposes -
//!   and [`Events::send`], a publish into the same ECS queue. Polled from
//!   inside an ordinary callback rather than delivered through a callback of
//!   its own, so the lifecycle stays the eight the C# model has.
//! - **Hierarchy** ([`hierarchy`]): [`parent`](ScriptCtx::parent),
//!   [`children`](ScriptCtx::children), [`is_alive`](ScriptCtx::is_alive);
//!   world-wide node queries ([`world`]) through [`World`].
//! - **Structural commands** ([`commands`]): [`instantiate`](ScriptCtx::instantiate),
//!   [`reparent`](ScriptCtx::reparent), [`teleport_3d`](ScriptCtx::teleport_3d),
//!   [`destroy`](ScriptCtx::destroy),
//!   [`destroy_delayed`](ScriptCtx::destroy_delayed),
//!   [`set_enabled`](ScriptCtx::set_enabled), and the node creation on
//!   [`World`]. Every one rides the *same*
//!   deferred command queue the managed C# packets use. Alongside them sits
//!   [`set_script_enabled`](ScriptCtx::set_script_enabled), which is *not* a
//!   world mutation at all but a flip of this instance's own lifecycle bit (see
//!   [`crate::lifecycle`]) - the mirror of the managed `Script.enabled`.
//! - **Assets** ([`assets`]): load and read assets through [`AssetHandle`].
//! - **Persistence** ([`persistence`]): save slots through
//!   [`save_system`](ScriptCtx::save_system) and options documents through
//!   [`options`](ScriptCtx::options), in the store the managed `SaveSystem` and
//!   `Options` use. Both hand back handles that hold the store, not the world.
//! - **Application** ([`application`]): [`Application`], the play state, quit
//!   request, frame-demand policies and frame-rate cap over the host's
//!   `AppExit`, `FrameDemand` and `PlayerSettings` resources.
//! - **Logging** ([`debug`]): [`Debug`], lines written through the host's
//!   [`DebugSeam`] to the log path managed `Debug.Log` reaches.
//!
//! The time types match the engine's authoritative [`acacia_app::Time`]
//! resource: `delta_time` and `fixed_delta_time` are `f32` seconds, `elapsed_time`
//! is `f64` seconds.

mod application;
mod assets;
mod behavior;
mod commands;
mod components;
mod debug;
mod declared_view;
mod error;
mod events;
mod hierarchy;
mod persistence;
mod project_settings;
mod resolve;
mod resources;
mod violation;
mod world;

#[cfg(test)]
#[path = "../tests/ctx/mod.rs"]
mod tests;

use core::cell::Cell;

use acacia_ecs::{
    Access, Borrow, BorrowMut, Component, ComponentRegistry, ComponentRowMut, ComponentTypeId, Entity, ResMut,
    Resource, WorldAccess,
};
use acacia_scripting_core::ScriptTypeId;

use crate::access::{read_component, read_resource, resource_name, write_resource};
use crate::mask::Callback;

use declared_view::DeclaredView;
use violation::INSTANTIATE_GUIDANCE;

pub use application::{Application, ApplicationSeam, OpenUrlError};
pub use assets::{
    AssetError, AssetGroupHandle, AssetHandle, AssetLoadError, AssetSeam, Assets, DataError, SpawnOptions,
    SpawnPlacement,
};
pub use commands::{CommandSeam, ReparentMode};
pub use debug::{Debug, DebugSeam};
pub use error::{ApplicationError, SpawnError, TeleportError};
pub use events::{EventStream, Events};
pub use persistence::{
    AutoSaveConfig, Options, OptionsChangedHandle, OptionsType, PersistenceError, PersistenceFieldSchema,
    PersistenceRegistry, PersistenceSeam, PersistenceStore, PersistenceTypeSchema, RawAutoSaveConfig,
    RawOptionsChangedHandler, SaveDocument, SaveMetadata, SavePayload, SaveReadResult, SaveSlotInfo,
    SaveStorageAvailability, SaveStorageStatus, SaveSystem, SaveTask, SaveThumbnail, clear_persistence_seam,
    register_persistence_seam,
};
pub use project_settings::{ProjectSettings, ProjectSettingsType, SettingsSeam};
pub use resolve::{ComponentIds, EventIds, ResourceIds, ScriptSeams};
pub use resources::ResourceSet;
pub use world::World;

/// Context passed by reference into every lifecycle callback.
///
/// The context borrows the world, identity seams, and optional access declaration
/// for the callback's lifetime. Component and resource access remains guarded
/// by the ECS borrow cells. A mutable component reference also borrows this
/// context, so its stored row guard cannot be released while the reference lives.
///
/// Exclusive callbacks can reach every component. Declared callbacks check each
/// operation against their access list; an undeclared operation raises a
/// diagnostic caught by the callback's fault boundary. Entity allocation through
/// `instantiate` is restricted to exclusive callbacks.
pub struct ScriptCtx<'w> {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    unscaled_delta_time: f32,
    unscaled_elapsed: f64,
    world: CtxWorld<'w>,
    seams: &'w ScriptSeams,
    /// The component row this context is currently holding exclusively, if any:
    /// the write guard behind the `&mut T` the last
    /// [`get_mut`](Self::get_mut) / [`get_on_mut`](Self::get_on_mut) handed
    /// out. Parked here rather than dropped so the borrow the ECS checked is
    /// still held while the script writes through it. Released by the next
    /// component reach and, at the latest, when the context drops.
    held: Cell<Option<ComponentRowMut<'w>>>,
    /// The script column this context is dispatching *into*, i.e. which of the
    /// entity's script instances `&mut self` is. Set by the dispatcher through
    /// [`ScriptCtx::for_instance`], so a self-targeting operation
    /// ([`set_script_enabled`](ScriptCtx::set_script_enabled)) can name the
    /// instance. `None` on a context built outside a callback dispatch.
    self_cid: Option<ComponentTypeId>,
    behavior_owner: Option<ComponentTypeId>,
}

/// The world view a [`ScriptCtx`] carries. See the type docs.
#[derive(Clone, Copy)]
enum CtxWorld<'w> {
    /// Exclusive dispatch (attach, teardown, exclusive runners): the whole
    /// world is reachable, through the shared provenance of the dispatcher's
    /// [`WorldAccess`] rather than a unique pointer.
    Exclusive(WorldAccess<'w>),
    /// A declared-access view: only declared data is reachable.
    Declared(DeclaredView<'w>),
}

impl<'w> ScriptCtx<'w> {
    /// Build an **exclusive** context for `entity` with the given timing, over
    /// the world `cell` reaches and the host's identity `seams`.
    ///
    /// Timing uses seconds; all context dependencies remain borrowed until
    /// the context and its held component guard are dropped.
    pub(crate) fn new(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: WorldAccess<'w>,
        seams: &'w ScriptSeams,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            unscaled_delta_time: delta_time,
            unscaled_elapsed: elapsed,
            world: CtxWorld::Exclusive(cell),
            seams,
            held: Cell::new(None),
            self_cid: None,
            behavior_owner: None,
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
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_declared(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: WorldAccess<'w>,
        access: &'w Access,
        seams: &'w ScriptSeams,
        script_name: &'w str,
        callback: Callback,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            unscaled_delta_time: delta_time,
            unscaled_elapsed: elapsed,
            world: CtxWorld::Declared(DeclaredView {
                world: cell,
                access,
                entity,
                script_name,
                callback: Some(callback),
            }),
            seams,
            held: Cell::new(None),
            self_cid: None,
            behavior_owner: None,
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

    /// The type and the attachment identity of the instance this context
    /// dispatches into, if any.
    pub(crate) fn attachment(&self) -> Option<(ScriptTypeId, u64)> {
        self.bound_instance()
            .map(|instance| (instance.script, instance.identity))
    }

    /// The attachment this context dispatches into, as a bound callback
    /// names it, if any.
    pub(crate) fn bound_instance(&self) -> Option<crate::bound::BoundInstance> {
        let component = self.self_cid?;
        let identity = self
            .native_script_states()?
            .attachment_identity(self.entity, component)?;
        let script = self.component_registry().get(component)?;
        Some(crate::bound::BoundInstance {
            entity: self.entity,
            script: ScriptTypeId::from_name(script.name),
            component,
            identity,
        })
    }

    /// Whether this context is declared-access and `component` is a host
    /// component its declaration does not name in `write`.
    pub(crate) fn undeclared_write(&self, component: &str) -> bool {
        self.declared_view().is_some_and(|view| {
            self.component_registry()
                .iter()
                .find(|info| info.name == component)
                .is_some_and(|info| !view.access().component_writes().contains(&info.type_id))
        })
    }

    /// Access the UI DOM document for `canvas`.
    ///
    /// Reads execute immediately against the mounted UI entities; mutations
    /// enqueue onto the script command queue and flush at the callback boundary
    /// before UI layout and paint.
    #[cfg(feature = "ui")]
    pub fn ui_document(&self, canvas: Entity) -> acacia_ui_mount::dom::Document<'w> {
        if let Some(view) = self.declared_view() {
            view.structural_violation("ui_document", violation::UI_DOCUMENT_GUIDANCE);
        }
        acacia_ui_mount::engine::document_deferred(
            self.world_access(),
            canvas,
            self.seams().commands().push_world_command_fn(),
        )
    }

    /// The placement of a world-space canvas at `node`, or `None` when `node`
    /// is not a live 2D or 3D node.
    #[cfg(feature = "ui")]
    pub fn ui_world_placement(&self, node: Entity) -> Option<acacia_ui_mount::UIWorldPlacement> {
        acacia_ui_mount::engine::world_placement_of(self.world_access().world(), node)
    }

    /// Bind a method on the currently running script instance as a DOM
    /// [`acacia_ui_api::UIListener`].
    #[cfg(feature = "ui")]
    pub fn ui_listener<S: 'static>(
        &self,
        method: fn(&mut S, &mut acacia_ui_api::UIEvent, &mut ScriptCtx<'_>),
    ) -> acacia_ui_api::UIListener {
        crate::ui::bind_dom_listener(self, method)
    }

    pub(crate) fn for_behavior(mut self, cid: ComponentTypeId) -> Self {
        self.self_cid = Some(cid);
        self.behavior_owner = Some(cid);
        if let CtxWorld::Declared(ref mut view) = self.world {
            view.callback = None;
        }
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
    pub fn elapsed_time(&self) -> f64 {
        self.elapsed
    }

    /// Unscaled seconds elapsed since the previous frame (`"real"` clock).
    pub fn unscaled_delta_time(&self) -> f32 {
        self.unscaled_delta_time
    }

    /// Unscaled seconds elapsed since startup (`"real"` clock).
    pub fn unscaled_elapsed_time(&self) -> f64 {
        self.unscaled_elapsed
    }

    /// Populate `"real"` unscaled timing fields on a freshly constructed context.
    pub(crate) fn with_unscaled_timing(mut self, unscaled_delta_time: f32, unscaled_elapsed: f64) -> Self {
        self.unscaled_delta_time = unscaled_delta_time;
        self.unscaled_elapsed = unscaled_elapsed;
        self
    }

    // ---- Private per-arm world helpers -----------------------------------
    //
    // These are visible to the `ctx` submodules (descendant modules see an
    // ancestor's private items) and are the *only* place the world is reached.
    // Each gates on the world view where the declared arm needs it (panicking
    // on any undeclared reach), then projects through `world_access`, the one
    // shared `WorldAccess` both arms reach the world by.

    /// Reborrow the host identity seams.
    pub(crate) fn seams(&self) -> &'w ScriptSeams {
        self.seams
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
    fn world_ref(&self) -> &'w acacia_ecs::World {
        match self.world {
            CtxWorld::Exclusive(world) => world.world(),
            CtxWorld::Declared(view) => view.world.world(),
        }
    }

    /// The shared world capability this context reaches the world through, in
    /// either arm. Every world helper projects through it, and `WorldAccess`'s
    /// component and resource accessors hand back *guards*, so a borrow taken
    /// here is checked by the ECS's own cells for as long as it is held.
    pub(crate) fn world_access(&self) -> WorldAccess<'w> {
        match self.world {
            CtxWorld::Exclusive(world) => world,
            CtxWorld::Declared(view) => view.world,
        }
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
    fn declared_view(&self) -> Option<DeclaredView<'w>> {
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
    pub(crate) fn release_component_borrow(&self) {
        self.held.take();
    }

    /// Shared scoped borrow of component `id` (named `name`) on `node`, gated by
    /// the declared access in the declared arm (an undeclared read raises the
    /// designed [`Violation`] naming `name`).
    ///
    /// The guard holds `id`'s column read-borrowed for as long as the caller
    /// keeps it and cannot outlive `&self`, so the projection is covered by the
    /// ECS's own cell for every read through it.
    fn component_ref<T: 'static>(&self, node: Entity, id: ComponentTypeId, name: &str) -> Option<Borrow<'_, T>> {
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
    fn component_mut_ref<T: 'static>(&mut self, node: Entity, id: ComponentTypeId, name: &str) -> Option<&mut T> {
        self.assert_not_self_row(node, id, name);
        self.release_component_borrow();
        let row = match self.world {
            // Exclusive dispatch owns every column, so no declaration gates the
            // borrow; taking it still marks the row changed and refuses a
            // column some other caller is holding.
            CtxWorld::Exclusive(_) => self.world_access().component_row_mut_by_id_unasserted(node, id),
            CtxWorld::Declared(view) => {
                view.require_writable(id, name);
                // The write is declared, so the scheduler makes this the unique
                // writer of `id`: the borrow aliases nothing another
                // non-conflicting worker can reach.
                self.world_access().component_row_mut_by_id(node, id)
            }
        }?;
        self.held.get_mut().insert(row).typed_mut::<T>()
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
    /// -> [`ResourceAccessor`](crate::access::ResourceAccessor) - so only a resource the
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
    ///
    /// Takes `&self` so one lend can hold several of these guards at once; the
    /// public lends ([`resource_mut`](Self::resource_mut) and
    /// [`resources_mut`](Self::resources_mut)) take `&mut self`, which keeps a
    /// write a `&mut ScriptCtx` call. Two guards of one type overlap in its
    /// slot, and the slot's cell refuses the second with its designed panic.
    fn resource_mut_ref<T: Resource>(&self) -> Option<BorrowMut<'_, T>> {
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
    fn native_script_states_mut(&mut self) -> Option<ResMut<'_, crate::lifecycle::NativeScriptStates>> {
        // The guard borrows `self`, so the world outlives it.
        self.world_access()
            .resources()
            .borrow_mut::<crate::lifecycle::NativeScriptStates>()
    }

    /// Shared access to the lifecycle side table, as the live guard.
    fn native_script_states(&self) -> Option<Borrow<'_, crate::lifecycle::NativeScriptStates>> {
        self.world_access()
            .resources()
            .borrow::<crate::lifecycle::NativeScriptStates>()
    }

    /// Whether `node` is a currently-live entity, per world view. The exclusive
    /// arm owns the entity allocator; a declared node declares the allocator
    /// read, which the scheduler serializes against any allocator writer.
    fn node_is_alive(&self, node: Entity) -> bool {
        self.world_access().is_alive(node)
    }
}
