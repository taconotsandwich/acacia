//! The one component-identity seam: host-issued ids resolved by *name*.
//!
//! # Why not `ComponentTypeId::of::<T>()`
//!
//! [`ComponentTypeId::of`] is backed by process-global statics (a `OnceLock`
//! map plus an atomic counter). A *plugin* cdylib links its own copy of those
//! statics, so a plugin-side `of::<T>()` would mint ids that conflict with the
//! host's. A [`ScriptCtx`](super::ScriptCtx) therefore never calls it. Instead
//! it resolves each component type through the **host** by the type's
//! [`Component::name`], which is process-global data (the name the host
//! registered the column under), and caches the host-issued
//! [`ComponentTypeId`] per Rust type in a plugin-local map.
//!
//! # Uniform over engine and script components
//!
//! The lookup is a single scan of the host's component registry for the entry
//! whose `name` equals `T::name()`. That covers **engine** components (whose
//! `#[derive(Component)]` name is the bare type ident, e.g. `"Parent"`,
//! `"LocalTransform3D"`) and **Rust script structs** identically: a script
//! struct also `impl`s [`Component`] (emitted by `#[script]`) with the same
//! name the host registered its dynamic column under (`<crate>::<Ident>`). The
//! two name spaces never collide, so one scan serves both.
//!
//! The cache key is `std::any::TypeId::of::<T>()` - a *plugin-local* per-type
//! id used only as a map key, never as cross-boundary component identity, so it
//! is immune to the landmine above.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use acacia_ecs::{Component, ComponentRegistry, ComponentTypeId};

/// Resolves a Rust component type to its host-issued [`ComponentTypeId`] by
/// component name, caching the result per Rust type.
///
/// One [`ComponentIds`] is threaded (by pointer) through a
/// [`ScriptCtx`](super::ScriptCtx) for the whole of a dispatch; its cache lives
/// as long as the resolver, so a type is scanned from the registry at most once
/// after it first appears. Read accessors resolve through a shared `&self`, so
/// the cache uses interior mutability.
pub struct ComponentIds {
    /// Positive resolutions only: `TypeId::of::<T>()` -> host component id. A
    /// miss is never cached, so a type registered *after* a failed lookup is
    /// found on the next attempt.
    cache: RefCell<HashMap<TypeId, ComponentTypeId>>,
    /// Number of registry scans performed (one per type on first success, plus
    /// one per attempt for a still-unregistered type). Exposed via [`scans`]
    /// so tests can prove the seam is hit at most once per resolved type.
    ///
    /// [`scans`]: ComponentIds::scans
    scans: Cell<u32>,
}

impl ComponentIds {
    /// A fresh, empty resolver.
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(HashMap::new()),
            scans: Cell::new(0),
        }
    }

    /// Resolve `T`'s host component id against `registry` by name on a cache
    /// miss, caching a success. Returns `None` if no column is registered under
    /// `T::name()`.
    ///
    /// The registry is the only thing name resolution needs, so this takes it
    /// directly rather than a `&World`: the declared-access context projects the
    /// registry out of an `UnsafeWorldCell` (no `&World`), while the exclusive
    /// context passes `world.component_registry()` - both hit the same seam.
    pub(crate) fn resolve_in<T: Component>(
        &self,
        registry: &ComponentRegistry,
    ) -> Option<ComponentTypeId> {
        let key = TypeId::of::<T>();
        // Release the borrow before the miss path (which takes a mutable one).
        let cached = self.cache.borrow().get(&key).copied();
        if let Some(id) = cached {
            return Some(id);
        }

        // Cache miss: this is the one place the host registry is scanned. Count
        // it so tests can assert the seam is touched at most once per type.
        self.scans.set(self.scans.get().saturating_add(1));
        let name = T::name();
        let id = registry
            .iter()
            .find(|info| info.name == name)
            .map(|info| info.type_id)?;
        self.cache.borrow_mut().insert(key, id);
        Some(id)
    }

    /// The number of registry scans performed so far. A type is scanned once on
    /// its first successful resolution and never again; an unregistered type is
    /// re-scanned on every attempt until it appears.
    pub fn scans(&self) -> u32 {
        self.scans.get()
    }
}

impl Default for ComponentIds {
    fn default() -> Self {
        Self::new()
    }
}
