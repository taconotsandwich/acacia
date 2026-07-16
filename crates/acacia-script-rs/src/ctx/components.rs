//! Component access on the context's own node and on other nodes.
//!
//! This surface is deliberately read/mutate only - there is **no** `insert` and
//! **no** `remove`. Runtime component-attach is forbidden in this engine
//! (components are authored on prototypes and cloned in via
//! [`instantiate`](super::ScriptCtx::instantiate)); a script mutates existing
//! component data, it never changes an entity's set of components.
//!
//! # SAFETY: the byte-reinterpretation invariant
//!
//! [`get`](super::ScriptCtx::get) and friends reinterpret a component column's
//! raw bytes as `&T` / `&mut T`. This is sound because of a workspace-wide
//! layout agreement:
//!
//! - the id used is the one the host registered the column under `T::name()`
//!   (resolved by the name seam, never `ComponentTypeId::of`), and that column
//!   stores values of the exact Rust type `T` with `T`'s own layout;
//! - host and plugin are one Cargo workspace, built with one toolchain, profile
//!   and target, so `T`'s in-memory layout is identical on both sides.
//!
//! The caller must therefore only name a `T` that is the unique type registered
//! under `T::name()`. Engine components use their bare ident and script structs
//! use `<crate>::<Ident>`, so the two spaces never collide and the resolved
//! column always stores exactly `T`.

use acacia_ecs::{Component, Entity};

use super::ScriptCtx;

impl ScriptCtx {
    /// Shared access to a `T` component on this script's own node, or `None`.
    pub fn get<T: Component>(&self) -> Option<&T> {
        self.get_on::<T>(self.entity)
    }

    /// Exclusive access to a `T` component on this script's own node, or `None`.
    pub fn get_mut<T: Component>(&mut self) -> Option<&mut T> {
        let entity = self.entity;
        self.get_on_mut::<T>(entity)
    }

    /// Whether this script's own node carries a `T` component.
    ///
    /// In a declared-access script, `T` must be declared (read or write) or this
    /// raises the designed violation naming `T` - the same gate every reach
    /// through the context enforces (archetype presence is a read of `T`'s
    /// column).
    pub fn has<T: Component>(&self) -> bool {
        match self.resolve::<T>() {
            Some(id) => self.has_component(self.entity, id, T::name()),
            None => false,
        }
    }

    /// Shared access to a `T` component on `node`, or `None` if the node is dead
    /// or does not carry one.
    ///
    /// In a declared-access script, `T` must be declared for reading; otherwise
    /// this raises the designed violation naming `T` (caught by the runner's
    /// panic isolation).
    pub fn get_on<T: Component>(&self, node: Entity) -> Option<&T> {
        let id = self.resolve::<T>()?;
        let ptr = self.component_ptr(node, id, T::name())?;
        // SAFETY: `id` is the column registered under `T::name()`, whose
        // elements are `T` (module invariant); `ptr` addresses a live element of
        // that column and stays valid while `&self` - hence the world borrow -
        // is held and no structural mutation runs. In the declared arm the read
        // is declared, so no concurrent worker writes this column.
        Some(unsafe { &*ptr.cast::<T>() })
    }

    /// Exclusive access to a `T` component on `node`, or `None` if the node is
    /// dead or does not carry one.
    ///
    /// In a declared-access script, `T` must be declared for writing; otherwise
    /// this raises the designed violation naming `T` (caught by the runner's
    /// panic isolation).
    pub fn get_on_mut<T: Component>(&mut self, node: Entity) -> Option<&mut T> {
        let id = self.resolve::<T>()?;
        // SAFETY (call): the per-arm helper returns `None` for a dead node or
        // absent column; in the declared arm the write is declared, so the
        // scheduler makes this the unique writer of `id`.
        // SAFETY (deref): `id`'s column stores `T` (module invariant); `ptr`
        // addresses a live element, uniquely borrowed via `&mut self`.
        let ptr = self.component_ptr_mut(node, id, T::name())?;
        Some(unsafe { &mut *ptr.cast::<T>() })
    }
}
