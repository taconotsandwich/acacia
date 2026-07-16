//! The per-callback script context - the world-facing surface v1.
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
//!   a direct forward to the world's `TypeId`-keyed resource map. Input, audio,
//!   time, ... are plain resources reached through these two generics; there are
//!   no domain service methods.
//! - **Hierarchy** ([`hierarchy`]): [`parent`](ScriptCtx::parent),
//!   [`children`](ScriptCtx::children), [`find_node`](ScriptCtx::find_node),
//!   [`is_alive`](ScriptCtx::is_alive).
//! - **Structural commands** ([`commands`]): [`instantiate`](ScriptCtx::instantiate),
//!   [`set_parent`](ScriptCtx::set_parent), [`destroy`](ScriptCtx::destroy),
//!   [`destroy_delayed`](ScriptCtx::destroy_delayed),
//!   [`set_enabled`](ScriptCtx::set_enabled). Every one rides the *same*
//!   deferred command queue the managed C# packets use.
//!
//! The time types match the engine's authoritative
//! [`acacia_scripting_core::time::TimeResource`] exactly: `delta_time` and
//! `fixed_delta_time` are `f32` seconds, `elapsed` is `f64` seconds.

mod commands;
mod components;
mod hierarchy;
mod resolve;
mod resources;

#[cfg(test)]
mod tests;

use std::any::TypeId;

use acacia_ecs::{
    Access, Component, ComponentRegistry, ComponentTypeId, Entity, Resource, UnsafeWorldCell, World,
};

pub use resolve::ComponentIds;

/// Context passed by reference into every lifecycle callback.
///
/// A `ScriptCtx` holds raw pointers to the [`World`] and to the host's
/// component-id resolver ([`ComponentIds`]) rather than references, because it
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
///   [`Access`]. Only the components and resources the script declared (plus its
///   own column) are reachable; the scheduler runs such a script concurrently
///   with any non-conflicting system, so reaching *undeclared* data would alias
///   another worker. The declared arm therefore has no path to undeclared data:
///   an out-of-view component/resource access **panics** (a crude but sound
///   failure, caught by the runner's per-callback panic isolation), and a
///   whole-world operation that cannot be expressed as declared access
///   (`find_node`, `instantiate`, ...) panics likewise.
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
/// - `components` points to one live `ComponentIds`, mutated only through its
///   own interior-mutability cache.
///
/// Every `unsafe` dereference in this module relies on exactly this contract.
pub struct ScriptCtx {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    world: CtxWorld,
    components: *const ComponentIds,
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
/// declaration is ever touched.
#[derive(Clone, Copy)]
struct DeclaredView {
    cell: UnsafeWorldCell<'static>,
    access: *const Access,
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

    /// Panic unless `id` is declared readable (a read, or the stronger write).
    fn require_readable(&self, id: ComponentTypeId) {
        let access = self.access();
        assert!(
            access.component_reads().contains(&id) || access.component_writes().contains(&id),
            "declared Rust script accessed component id {id:?} for reading but did not declare \
             it; add it to `#[script(access(read(..)))]`",
        );
    }

    /// Panic unless `id` is declared writable.
    fn require_writable(&self, id: ComponentTypeId) {
        assert!(
            self.access().component_writes().contains(&id),
            "declared Rust script accessed component id {id:?} for writing but did not declare \
             it; add it to `#[script(access(write(..)))]`",
        );
    }

    /// Panic unless `tid` is declared readable as a resource.
    fn require_resource_read(&self, tid: TypeId) {
        let access = self.access();
        assert!(
            access.resource_reads().contains(&tid) || access.resource_writes().contains(&tid),
            "declared Rust script read a resource it did not declare; add it to \
             `#[script(access(resource_read(..)))]`",
        );
    }

    /// Panic unless `tid` is declared writable as a resource.
    fn require_resource_write(&self, tid: TypeId) {
        assert!(
            self.access().resource_writes().contains(&tid),
            "declared Rust script wrote a resource it did not declare; add it to \
             `#[script(access(resource_write(..)))]`",
        );
    }
}

impl ScriptCtx {
    /// Build an **exclusive** context for `entity` with the given timing, over
    /// `world` and the host's component-id resolver `components`.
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
        components: &ComponentIds,
    ) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
            world: CtxWorld::Exclusive(world as *mut World),
            components: components as *const ComponentIds,
        }
    }

    /// Build a **declared-access** context for `entity`: it may reach only the
    /// components and resources `access` declares (plus the script's own
    /// column). Any out-of-view access panics crudely - see the
    /// [world-view docs](ScriptCtx#world-views-exclusive-vs-declared).
    ///
    /// # Safety
    ///
    /// The caller (the declared parallel runner) upholds the
    /// [type-level invariant](ScriptCtx#safety-invariant): `cell` wraps a live
    /// `World`, `access` is the live `Access` the scheduler is enforcing for
    /// this dispatch, and `components` is a live resolver - all outliving every
    /// use of the returned context, none otherwise aliased for its declared
    /// projection.
    pub unsafe fn new_declared(
        entity: Entity,
        delta_time: f32,
        fixed_delta_time: f32,
        elapsed: f64,
        cell: UnsafeWorldCell<'_>,
        access: &Access,
        components: &ComponentIds,
    ) -> Self {
        // The cell and access are stored with erased lifetimes behind raw
        // pointers, exactly as `world`/`components` are; the caller's invariant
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
            }),
            components: components as *const ComponentIds,
        }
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

    /// Reborrow the host component-id resolver.
    fn ids(&self) -> &ComponentIds {
        // SAFETY: by the type-level invariant, `self.components` is a valid,
        // live `ComponentIds` for as long as `&self` is held.
        unsafe { &*self.components }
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

    /// Shared raw pointer to component `id` on `node`, gated by the declared
    /// access in the declared arm (undeclared read panics).
    fn component_ptr(&self, node: Entity, id: ComponentTypeId) -> Option<*const u8> {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_component_ptr_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_readable(id);
                // SAFETY: read is declared (checked above), the scheduler
                // serializes any writer of `id`, and the cell wraps the live
                // world; the projection forms no `&World`.
                unsafe { view.cell.get_component_ptr_by_id(node, id) }
            }
        }
    }

    /// Exclusive raw pointer to component `id` on `node`, gated by the declared
    /// access in the declared arm (undeclared write panics).
    fn component_ptr_mut(&mut self, node: Entity, id: ComponentTypeId) -> Option<*mut u8> {
        match self.world {
            // SAFETY: `&mut self` grants the unique world access the exclusive
            // `get_component_ptr_mut_by_id` demands.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_component_ptr_mut_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_writable(id);
                // SAFETY: write is declared (checked above); the scheduler makes
                // this the unique writer of `id`, so the projected `*mut` aliases
                // nothing another non-conflicting worker can reach.
                unsafe { view.cell.get_component_ptr_mut_by_id(node, id) }
            }
        }
    }

    /// Whether `node` carries component `id`, gated in the declared arm.
    fn has_component(&self, node: Entity, id: ComponentTypeId) -> bool {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).has_component_by_id(node, id) },
            CtxWorld::Declared(view) => {
                view.require_readable(id);
                // SAFETY: read is declared; cell wraps the live world.
                unsafe { view.cell.has_component_by_id(node, id) }
            }
        }
    }

    /// Shared access to resource `T`, gated in the declared arm.
    fn resource_ref<T: Resource>(&self) -> Option<&T> {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_resource::<T>() },
            CtxWorld::Declared(view) => {
                view.require_resource_read(TypeId::of::<T>());
                // SAFETY: read is declared; the scheduler serializes any writer
                // of `T`; cell wraps the live world.
                unsafe { view.cell.get_resource::<T>() }
            }
        }
    }

    /// Exclusive access to resource `T`, gated in the declared arm.
    fn resource_mut_ref<T: Resource>(&mut self) -> Option<&mut T> {
        match self.world {
            // SAFETY: `&mut self` grants unique world access.
            CtxWorld::Exclusive(world) => unsafe { (*world).get_resource_mut::<T>() },
            CtxWorld::Declared(view) => {
                view.require_resource_write(TypeId::of::<T>());
                // SAFETY: write is declared; the scheduler makes this the unique
                // accessor of `T`; cell wraps the live world.
                unsafe { view.cell.get_resource_mut::<T>() }
            }
        }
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
    /// world-global state not expressible as declared access (name/id lookups).
    /// The declared arm has no sound path to it and panics crudely.
    fn whole_world_ref(&self, op: &str) -> &World {
        match self.world {
            // SAFETY: exclusive world borrow for `&self`.
            CtxWorld::Exclusive(world) => unsafe { &*world },
            CtxWorld::Declared(_) => panic!(
                "declared Rust script called `{op}`, which needs whole-world access not \
                 expressible as declared access; it is unavailable to access-carrying scripts",
            ),
        }
    }

    /// The whole world as an exclusive borrow, for structural operations that
    /// mutate world-global state immediately. The declared arm panics crudely
    /// (its structural commands are instead deferred to the flush barrier).
    fn whole_world_mut(&mut self, op: &str) -> &mut World {
        match self.world {
            // SAFETY: `&mut self` grants unique world access.
            CtxWorld::Exclusive(world) => unsafe { &mut *world },
            CtxWorld::Declared(_) => panic!(
                "declared Rust script called `{op}`, which mutates the whole world immediately; \
                 it is unavailable to access-carrying scripts (defer via a command instead)",
            ),
        }
    }
}
