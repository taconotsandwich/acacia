//! The two lifetime-free handles the script context is built out of.
//!
//! [`ScriptCtx`](crate::ctx::ScriptCtx) crosses the plugin ABI as an opaque
//! `*mut ScriptCtx`, so it has to be a non-generic type with no lifetime
//! parameter - while everything it reaches is a borrow with one: the world, the
//! declared access, the script's name, a component row borrowed out of a
//! column. This module is where that gap is bridged, and the only place in the
//! crate where it is:
//!
//! - [`Live<T>`] carries an address the context was built from and hands back a
//!   reference at whatever lifetime the caller's own signature ties it to. It
//!   replaces the bare `*const T` fields the context used to carry, so the
//!   whole context has exactly one place a stored address becomes a reference
//!   again.
//! - [`LiveRow`] parks a component write guard borrowed out of an `acacia-ecs`
//!   column cell. A `&mut T` the context hands a script therefore stays covered
//!   by that cell for as long as the context holds the row - an overlapping
//!   borrow raises the cell's designed panic - instead of being covered by
//!   nothing at all, which is what a bare row address gave.
//!
//! Both rest on the one contract the context documents (see
//! [`ScriptCtx`](crate::ctx::ScriptCtx)): a context is built only by the host
//! dispatcher, from borrows that outlive every use of it, and it is dropped
//! before the dispatcher touches the world again. `LiveRow` needs no more than
//! that - the guard it parks is released when the context takes the next row,
//! when a shared reach releases it, or when the context drops, all of which
//! happen inside that window.

use acacia_ecs::ComponentRowMut;

/// A handle to a borrow the context was built from: an address plus the type
/// it addresses, with the lifetime dropped.
///
/// `Copy` by hand rather than by derive, so that a `Live<T>` over a non-`Copy`
/// (or unsized) `T` is still `Copy` - the context's world, access and script
/// name are all reached this way.
pub(crate) struct Live<T: ?Sized>(*const T);

impl<T: ?Sized> Clone for Live<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for Live<T> {}

impl<T: ?Sized> Live<T> {
    /// Take a handle to `value`. The caller keeps `value` alive for as long as
    /// any context holding the handle is reachable.
    pub(crate) fn new(value: &T) -> Self {
        Self(value as *const T)
    }

    /// Reborrow the value.
    ///
    /// The lifetime is the caller's to choose, so every caller is a `&self`
    /// method whose own signature pins it to the context's borrow. That is the
    /// same shape the context's raw pointer fields had, gathered into one
    /// function.
    pub(crate) fn get<'a>(self) -> &'a T {
        // SAFETY: by the context invariant the address is that of one live `T`
        // which outlives every use of the context, and the reference formed
        // here is shared, so it aliases nothing exclusive.
        unsafe { &*self.0 }
    }
}

/// A component row borrowed exclusively out of its column cell and parked in
/// the context, so the borrow lasts as long as the value handed to the script.
///
/// The context stores at most one of these: it releases the parked row before
/// borrowing the next, which is what keeps two successive writes to the *same*
/// column working rather than deadlocking on the cell.
pub(crate) struct LiveRow {
    row: ComponentRowMut<'static>,
}

impl LiveRow {
    /// Park `row` in a context, dropping the lifetime that ties it to the world
    /// borrow it came from.
    ///
    /// The context is the sole owner of the parked row and drops it inside the
    /// dispatch window the world borrow spans, so the erased lifetime is never
    /// outlived - the same trade [`Live`] makes for the world pointer itself.
    pub(crate) fn park<'w>(row: ComponentRowMut<'w>) -> Self {
        // SAFETY: the erased lifetime is not observed anywhere: the guard is
        // dropped by the context before the dispatcher regains the world, per
        // the context invariant.
        let row =
            unsafe { core::mem::transmute::<ComponentRowMut<'w>, ComponentRowMut<'static>>(row) };
        Self { row }
    }

    /// The parked row as a `T`, exclusively, for as long as the caller keeps
    /// the reference - which cannot outlive the parked guard, because it
    /// borrows this `LiveRow`.
    ///
    /// `T` must be the type the row's column stores; the context resolves the
    /// column by `T`'s registered name, which is the workspace-wide layout
    /// agreement that makes the row a `T` (see
    /// [`crate::ctx`](crate::ctx::ScriptCtx)).
    pub(crate) fn value_mut<T>(&mut self) -> &mut T {
        // SAFETY: the address is that of a live row of a column storing `T`,
        // held under this value's own write guard, so nothing else reaches it
        // while the returned reference lives.
        unsafe { &mut *self.row.as_mut_ptr().cast::<T>() }
    }
}
