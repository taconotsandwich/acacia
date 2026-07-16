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

use acacia_ecs::{Component, ComponentTypeId, Entity, World};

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
/// # Safety invariant
///
/// A `ScriptCtx` is only ever constructed by the host dispatcher (via
/// [`ScriptCtx::new`]) from a live `&mut World` and a live `&ComponentIds`, and
/// is handed to a callback as a `&mut ScriptCtx` that does not outlive that
/// borrow. For the whole time any `&ScriptCtx` / `&mut ScriptCtx` is reachable:
///
/// - `world` points to that one `World`, which stays alive and is borrowed
///   *exclusively* through this context - no other live reference aliases it;
/// - `components` points to that one `ComponentIds`, alive throughout, mutated
///   only through its own interior-mutability cache.
///
/// Every `unsafe` dereference in this module relies on exactly this contract,
/// so the borrows it hands back (`&T` / `&mut T` into a column, `&World`,
/// `&mut World`) are sound for the lifetime of the `&self` / `&mut self` that
/// produced them.
pub struct ScriptCtx {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
    world: *mut World,
    components: *const ComponentIds,
}

impl ScriptCtx {
    /// Build a context for `entity` with the given timing, over `world` and the
    /// host's component-id resolver `components`.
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
            world: world as *mut World,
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

    // ---- Private raw-pointer helpers -------------------------------------
    //
    // These are visible to the `ctx` submodules (descendant modules see an
    // ancestor's private items) and are the *only* place the raw world/resolver
    // pointers are dereferenced.

    /// Reborrow the world shared.
    fn world_ref(&self) -> &World {
        // SAFETY: by the type-level invariant, `self.world` is a valid, live
        // `World` that is not aliased for as long as `&self` is held, so
        // reborrowing it as a shared `&World` tied to `&self` is sound.
        unsafe { &*self.world }
    }

    /// Reborrow the world exclusively.
    fn world_mut(&mut self) -> &mut World {
        // SAFETY: by the type-level invariant, `self.world` is a valid, live
        // `World`; `&mut self` further guarantees no other borrow derived from
        // this context is live, so a unique `&mut World` tied to `&mut self` is
        // sound.
        unsafe { &mut *self.world }
    }

    /// Reborrow the host component-id resolver.
    fn ids(&self) -> &ComponentIds {
        // SAFETY: by the type-level invariant, `self.components` is a valid,
        // live `ComponentIds` for as long as `&self` is held.
        unsafe { &*self.components }
    }

    /// Resolve `T`'s host-issued component id by name (cached per type). The one
    /// identity seam; never `ComponentTypeId::of::<T>()` (see [`ComponentIds`]).
    fn resolve<T: Component>(&self) -> Option<ComponentTypeId> {
        self.ids().resolve::<T>(self.world_ref())
    }
}
