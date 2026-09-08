//! Component access on the context's own node and on other nodes.
//!
//! This surface is deliberately read/mutate only - there is **no** `insert` and
//! **no** `remove`. Runtime component-attach is forbidden in this engine
//! (components are authored on prototypes and cloned in via
//! [`instantiate`](super::ScriptCtx::instantiate)); a script mutates existing
//! component data, it never changes an entity's set of components.
//!
//! # Scoped borrows
//!
//! A read hands back the ECS's own read guard on the component's column, and a
//! write hands back a `&mut T` covered by the column's write guard, which the
//! context parks for exactly as long as the reference lives. Either way the
//! borrow the ECS checked is still held while the value is used, so an
//! overlapping borrow of that column raises the borrow cell's designed panic
//! instead of aliasing the row.
//!
//! # The byte-reinterpretation invariant
//!
//! [`get`](super::ScriptCtx::get) and friends reinterpret a component column's
//! rows as `&T` / `&mut T`. This is sound because of a workspace-wide layout
//! agreement:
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

use acacia_ecs::{Borrow, Component, Entity};

use super::ScriptCtx;

impl ScriptCtx<'_> {
    /// Shared access to a `T` component on this script's own node, or `None`.
    ///
    /// The guard reads as a `&T` (it derefs to one) and holds `T`'s column
    /// read-borrowed until it drops.
    pub fn get<T: Component>(&self) -> Option<Borrow<'_, T>> {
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
    ///
    /// The guard reads as a `&T` and holds `T`'s column read-borrowed until it
    /// drops; it cannot outlive the context it came from.
    pub fn get_on<T: Component>(&self, node: Entity) -> Option<Borrow<'_, T>> {
        let id = self.resolve::<T>()?;
        self.component_ref::<T>(node, id, T::name())
    }

    /// Exclusive access to a `T` component on `node`, or `None` if the node is
    /// dead or does not carry one.
    ///
    /// In a declared-access script, `T` must be declared for writing; otherwise
    /// this raises the designed violation naming `T` (caught by the runner's
    /// panic isolation).
    ///
    /// The reference is backed by the column's write guard, parked in the
    /// context for exactly as long as the reference lives, so the whole write
    /// happens under the borrow the ECS checked.
    pub fn get_on_mut<T: Component>(&mut self, node: Entity) -> Option<&mut T> {
        let id = self.resolve::<T>()?;
        self.component_mut_ref::<T>(node, id, T::name())
    }
}
