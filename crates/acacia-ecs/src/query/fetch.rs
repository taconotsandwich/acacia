use acacia_core::ComponentTypeId;

use super::access::Access;
use crate::archetype::ArchetypeTable;
use crate::change_detection::{ChangeCursor, ComponentChangeTrackers};
use crate::component::Component;

/// Trait for types that can be fetched from archetype tables during a query.
///
/// # Safety
///
/// Implementors must correctly report their access in `update_access`,
/// and `fetch` must only access data consistent with that access report.
/// `split_fetch` must divide the remaining rows into adjacent ranges at
/// `left_len`; any references held by the returned fetches must be disjoint so
/// the two fetches may be consumed concurrently, and their row bases must stay
/// consistent with the row indices passed to `fetch`.
pub unsafe trait WorldQuery {
    type Fetch<'w>: Send;
    type Item<'w>;

    /// Record what this query reads/writes.
    fn update_access(access: &mut Access);

    /// Return true if this archetype table can satisfy this query.
    fn matches_archetype(table: &ArchetypeTable) -> bool;

    /// Initialize the fetch state for a specific archetype table.
    ///
    /// # Safety
    ///
    /// The table must match (i.e., `matches_archetype` returned true). For the
    /// lifetime of the returned fetch, the caller must grant the component
    /// access reported by `update_access` and prevent structural table mutation.
    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_>;

    /// Split an unconsumed fetch into adjacent, disjoint row ranges.
    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>);

    /// Fetch a monotonically increasing row from this fetch's range.
    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w>;
}

/// Marker trait for `WorldQuery` types that only read data.
///
/// Types implementing this trait can be used with `World::query_each(&self)`,
/// which takes a shared reference to the world.
///
/// # Safety
///
/// Implementors must not produce mutable references from `fetch`.
pub unsafe trait ReadOnlyWorldQuery: WorldQuery {}

// ---------------------------------------------------------------------------
// &T -- shared component reference
// ---------------------------------------------------------------------------

pub struct ReadFetch<'w, T> {
    values: &'w [T],
    base_row: usize,
}

unsafe impl<T: Component> WorldQuery for &T {
    type Fetch<'w> = ReadFetch<'w, T>;
    type Item<'w> = &'w T;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        ReadFetch {
            values: table
                .typed_slice::<T>()
                .expect("typed query resolved to a non-typed component column"),
            base_row: 0,
        }
    }

    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
        let (left, right) = fetch.values.split_at(left_len);
        (
            ReadFetch {
                values: left,
                base_row: fetch.base_row,
            },
            ReadFetch {
                values: right,
                base_row: fetch.base_row + left_len,
            },
        )
    }

    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch
            .values
            .get(row - fetch.base_row)
            .expect("query row is outside its component slice")
    }
}

// SAFETY: &T only produces shared references.
unsafe impl<T: Component> ReadOnlyWorldQuery for &T {}

// ---------------------------------------------------------------------------
// &mut T -- exclusive component reference
// ---------------------------------------------------------------------------

/// Fetch state for `&mut T` queries. It is created only after exclusive access
/// to the component column has been established and owns one disjoint mutable
/// slice; splitting it preserves that disjointness.
pub struct WriteFetch<'w, T> {
    values: &'w mut [T],
    next_row: usize,
    change_trackers: &'w ComponentChangeTrackers,
    write_cursor: ChangeCursor,
}

unsafe impl<T: Component> WorldQuery for &mut T {
    type Fetch<'w> = WriteFetch<'w, T>;
    type Item<'w> = &'w mut T;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        let change_trackers = table
            .change_trackers(ComponentTypeId::of::<T>())
            .expect("matches_archetype was true but change tracker not found");
        WriteFetch {
            // SAFETY: `init_fetch`'s caller grants this fetch exclusive access
            // to T and prevents structural mutation for the fetch lifetime.
            values: unsafe {
                &mut *table
                    .typed_slice_mut_ptr::<T>()
                    .expect("typed query resolved to a non-typed component column")
            },
            next_row: 0,
            change_trackers,
            write_cursor,
        }
    }

    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
        let (left, right) = fetch.values.split_at_mut(left_len);
        (
            WriteFetch {
                values: left,
                next_row: fetch.next_row,
                change_trackers: fetch.change_trackers,
                write_cursor: fetch.write_cursor,
            },
            WriteFetch {
                values: right,
                next_row: fetch.next_row + left_len,
                change_trackers: fetch.change_trackers,
                write_cursor: fetch.write_cursor,
            },
        )
    }

    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        assert!(
            row >= fetch.next_row,
            "query rows must increase monotonically"
        );
        let remaining = std::mem::take(&mut fetch.values);
        let (_, remaining) = remaining.split_at_mut(row - fetch.next_row);
        let (value, tail) = remaining
            .split_first_mut()
            .expect("query row is outside its component slice");
        fetch.values = tail;
        fetch.next_row = row + 1;
        fetch.change_trackers.mark_changed(row, fetch.write_cursor);
        value
    }
}

// ---------------------------------------------------------------------------
// Option<&T> -- optional shared component reference
// ---------------------------------------------------------------------------

unsafe impl<T: Component> WorldQuery for Option<&T> {
    type Fetch<'w> = Option<ReadFetch<'w, T>>;
    type Item<'w> = Option<&'w T>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        if !table.has_component(ComponentTypeId::of::<T>()) {
            return None;
        }
        Some(ReadFetch {
            values: table
                .typed_slice::<T>()
                .expect("typed query resolved to a non-typed component column"),
            base_row: 0,
        })
    }

    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
        match fetch {
            Some(fetch) => {
                let (left, right) = <&T as WorldQuery>::split_fetch(fetch, left_len);
                (Some(left), Some(right))
            }
            None => (None, None),
        }
    }

    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch
            .as_mut()
            .map(|fetch| <&T as WorldQuery>::fetch(fetch, row))
    }
}

// SAFETY: Option<&T> only produces shared references.
unsafe impl<T: Component> ReadOnlyWorldQuery for Option<&T> {}

// ---------------------------------------------------------------------------
// Option<&mut T> -- optional exclusive component reference
// ---------------------------------------------------------------------------

unsafe impl<T: Component> WorldQuery for Option<&mut T> {
    type Fetch<'w> = Option<WriteFetch<'w, T>>;
    type Item<'w> = Option<&'w mut T>;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        if !table.has_component(ComponentTypeId::of::<T>()) {
            return None;
        }
        Some(unsafe { <&mut T as WorldQuery>::init_fetch(table, write_cursor) })
    }

    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
        match fetch {
            Some(fetch) => {
                let (left, right) = <&mut T as WorldQuery>::split_fetch(fetch, left_len);
                (Some(left), Some(right))
            }
            None => (None, None),
        }
    }

    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch
            .as_mut()
            .map(|fetch| <&mut T as WorldQuery>::fetch(fetch, row))
    }
}

// ---------------------------------------------------------------------------
// Entity -- fetch the entity handle itself
// ---------------------------------------------------------------------------

unsafe impl WorldQuery for acacia_core::Entity {
    type Fetch<'w> = ReadFetch<'w, acacia_core::Entity>;
    type Item<'w> = acacia_core::Entity;

    fn update_access(_access: &mut Access) {}

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        ReadFetch {
            values: table.entities(),
            base_row: 0,
        }
    }

    fn split_fetch<'w>(
        fetch: Self::Fetch<'w>,
        left_len: usize,
    ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
        let (left, right) = fetch.values.split_at(left_len);
        (
            ReadFetch {
                values: left,
                base_row: fetch.base_row,
            },
            ReadFetch {
                values: right,
                base_row: fetch.base_row + left_len,
            },
        )
    }

    fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        *fetch
            .values
            .get(row - fetch.base_row)
            .expect("query row is outside its entity slice")
    }
}

// SAFETY: Entity only produces Copy values, no references.
unsafe impl ReadOnlyWorldQuery for acacia_core::Entity {}

// ---------------------------------------------------------------------------
// Tuple impls (macro-generated, 0..=12 elements)
// ---------------------------------------------------------------------------

macro_rules! impl_world_query_tuple {
    () => {
        unsafe impl WorldQuery for () {
            type Fetch<'w> = ();
            type Item<'w> = ();

            fn update_access(_access: &mut Access) {}

            fn matches_archetype(_table: &ArchetypeTable) -> bool {
                true
            }

            unsafe fn init_fetch(
                _table: &ArchetypeTable,
                _write_cursor: ChangeCursor,
            ) -> Self::Fetch<'_> {
            }

            fn split_fetch<'w>(
                _fetch: Self::Fetch<'w>,
                _left_len: usize,
            ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
                ((), ())
            }

            fn fetch<'w>(_fetch: &mut Self::Fetch<'w>, _row: usize) -> Self::Item<'w> {
            }
        }

        // SAFETY: () produces no references at all.
        unsafe impl ReadOnlyWorldQuery for () {}
    };
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        unsafe impl<$($name: WorldQuery),+> WorldQuery for ($($name,)+) {
            type Fetch<'w> = ($($name::Fetch<'w>,)+);
            type Item<'w> = ($($name::Item<'w>,)+);

            fn update_access(access: &mut Access) {
                $($name::update_access(access);)+
            }

            fn matches_archetype(table: &ArchetypeTable) -> bool {
                $($name::matches_archetype(table))&&+
            }

            unsafe fn init_fetch(
                table: &ArchetypeTable,
                write_cursor: ChangeCursor,
            ) -> Self::Fetch<'_> {
                ($($name::init_fetch(table, write_cursor),)+)
            }

            fn split_fetch<'w>(
                fetch: Self::Fetch<'w>,
                left_len: usize,
            ) -> (Self::Fetch<'w>, Self::Fetch<'w>) {
                let ($($name,)+) = fetch;
                let ($($name,)+) = ($($name::split_fetch($name, left_len),)+);
                (($($name.0,)+), ($($name.1,)+))
            }

            #[allow(clippy::unused_unit)]
            fn fetch<'w>(fetch: &mut Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
                let ($($name,)+) = fetch;
                ($($name::fetch($name, row),)+)
            }
        }

        // SAFETY: a tuple is read-only if all elements are read-only.
        unsafe impl<$($name: ReadOnlyWorldQuery),+> ReadOnlyWorldQuery for ($($name,)+) {}
    };
}

impl_world_query_tuple!();
impl_world_query_tuple!(A);
impl_world_query_tuple!(A, B);
impl_world_query_tuple!(A, B, C);
impl_world_query_tuple!(A, B, C, D);
impl_world_query_tuple!(A, B, C, D, E);
impl_world_query_tuple!(A, B, C, D, E, F);
impl_world_query_tuple!(A, B, C, D, E, F, G);
impl_world_query_tuple!(A, B, C, D, E, F, G, H);
impl_world_query_tuple!(A, B, C, D, E, F, G, H, I);
impl_world_query_tuple!(A, B, C, D, E, F, G, H, I, J);
impl_world_query_tuple!(A, B, C, D, E, F, G, H, I, J, K);
impl_world_query_tuple!(A, B, C, D, E, F, G, H, I, J, K, L);
