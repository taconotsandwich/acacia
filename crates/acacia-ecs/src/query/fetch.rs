use acacia_core::ComponentTypeId;

use smallvec::SmallVec;

use super::access::Access;
use super::policy::ActivityPolicyKind;
use crate::archetype::{ActivityBits, ArchetypeTable};
use crate::borrow::{Borrow, BorrowMut};
use crate::change_detection::{ChangeCursor, ComponentChangeTrackers};
use crate::component::Component;

/// The components a query requires, inline for the usual short query.
pub type RequiredComponents = SmallVec<[ComponentTypeId; 8]>;

/// Trait for types that can be fetched from archetype tables during a query.
pub trait WorldQuery {
    /// Column access for one table, acquired once and held by the query param.
    type Guard<'w>;
    /// Row cursor reborrowed from a guard; enters rayon tasks, so it is `Send`.
    type Fetch<'q>: Send;
    type Item<'q>;

    /// Record what this query reads/writes.
    fn update_access(access: &mut Access);

    /// Return true if this archetype table can satisfy this query.
    fn matches_archetype(table: &ArchetypeTable) -> bool;

    /// Record the components a row must have enabled for
    /// [`Active`](super::Active) to visit it.
    fn required_components(out: &mut RequiredComponents);

    /// Acquire column access for a specific archetype table.
    fn init_guard(
        table: &ArchetypeTable,
        write_cursor: ChangeCursor,
        policy: ActivityPolicyKind,
    ) -> Self::Guard<'_>;

    /// Open a mutable row cursor by reborrowing a guard.
    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q>;

    /// Split an unconsumed fetch into adjacent, disjoint row ranges.
    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>);

    /// Fetch a monotonically increasing row from this fetch's range.
    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q>;
}

/// Trait for `WorldQuery` types that only read data.
pub trait ReadOnlyWorldQuery: WorldQuery {
    /// Open a row cursor by sharing a guard.
    fn fetch_shared<'q, 'w: 'q>(guard: &'q Self::Guard<'w>) -> Self::Fetch<'q>;
}

// ---------------------------------------------------------------------------
// &T -- shared component reference
// ---------------------------------------------------------------------------

pub struct ReadFetch<'q, T> {
    values: &'q [T],
    base_row: usize,
}

impl<T: Component> WorldQuery for &T {
    type Guard<'w> = Borrow<'w, [T]>;
    type Fetch<'q> = ReadFetch<'q, T>;
    type Item<'q> = &'q T;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn required_components(out: &mut RequiredComponents) {
        out.push(ComponentTypeId::of::<T>());
    }

    fn init_guard(
        table: &ArchetypeTable,
        _write_cursor: ChangeCursor,
        _policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        table
            .borrow_typed_slice::<T>()
            .expect("typed query resolved to a non-typed component column")
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        ReadFetch {
            values: guard,
            base_row: 0,
        }
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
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

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        fetch
            .values
            .get(row - fetch.base_row)
            .expect("query row is outside its component slice")
    }
}

impl<T: Component> ReadOnlyWorldQuery for &T {
    fn fetch_shared<'q, 'w: 'q>(guard: &'q Self::Guard<'w>) -> Self::Fetch<'q> {
        ReadFetch {
            values: guard,
            base_row: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// &mut T -- exclusive component reference
// ---------------------------------------------------------------------------

pub struct WriteGuard<'w, T> {
    values: BorrowMut<'w, [T]>,
    change_trackers: &'w ComponentChangeTrackers,
    write_cursor: ChangeCursor,
}

/// Fetch state for `&mut T` queries. Each fetch owns one disjoint mutable slice;
/// splitting it preserves that disjointness.
pub struct WriteFetch<'q, T> {
    values: &'q mut [T],
    next_row: usize,
    change_trackers: &'q ComponentChangeTrackers,
    write_cursor: ChangeCursor,
}

/// The change mark for one fetched row, at its query's write cursor.
pub(super) struct RowMark<'q> {
    change_trackers: &'q ComponentChangeTrackers,
    row: usize,
    write_cursor: ChangeCursor,
}

impl RowMark<'_> {
    pub(super) fn mark(self) {
        self.change_trackers
            .mark_changed(self.row, self.write_cursor);
    }
}

impl<'q, T> WriteFetch<'q, T> {
    /// Take a monotonically increasing row from this fetch's range, leaving
    /// it unmarked until its mark is applied.
    pub(super) fn take(&mut self, row: usize) -> (&'q mut T, RowMark<'q>) {
        assert!(
            row >= self.next_row,
            "query rows must increase monotonically"
        );
        let values = core::mem::take(&mut self.values);
        let (_, remaining) = values
            .split_at_mut_checked(row - self.next_row)
            .expect("query row is outside its component slice");
        let (value, tail) = remaining
            .split_first_mut()
            .expect("query row is outside its component slice");
        self.values = tail;
        self.next_row = row + 1;
        let mark = RowMark {
            change_trackers: self.change_trackers,
            row,
            write_cursor: self.write_cursor,
        };
        (value, mark)
    }
}

impl<T: Component> WorldQuery for &mut T {
    type Guard<'w> = WriteGuard<'w, T>;
    type Fetch<'q> = WriteFetch<'q, T>;
    type Item<'q> = &'q mut T;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn required_components(out: &mut RequiredComponents) {
        out.push(ComponentTypeId::of::<T>());
    }

    fn init_guard(
        table: &ArchetypeTable,
        write_cursor: ChangeCursor,
        _policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        let change_trackers = table
            .change_trackers(ComponentTypeId::of::<T>())
            .expect("matches_archetype was true but change tracker not found");
        WriteGuard {
            values: table
                .borrow_typed_slice_mut::<T>()
                .expect("typed query resolved to a non-typed component column"),
            change_trackers,
            write_cursor,
        }
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        WriteFetch {
            values: &mut guard.values,
            next_row: 0,
            change_trackers: guard.change_trackers,
            write_cursor: guard.write_cursor,
        }
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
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

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        let (value, mark) = fetch.take(row);
        mark.mark();
        value
    }
}

// ---------------------------------------------------------------------------
// Option<&T> -- optional shared component reference
// ---------------------------------------------------------------------------

/// The enable track an optional fetch consults. Only [`Active`](super::Active)
/// reads a disabled component as `None`.
fn optional_disabled(
    table: &ArchetypeTable,
    component: ComponentTypeId,
    policy: ActivityPolicyKind,
) -> Option<&ActivityBits> {
    (policy == ActivityPolicyKind::Active).then(|| {
        table
            .change_trackers(component)
            .expect("optional query column has no change state")
            .activity()
    })
}

fn optional_row_visible(disabled: Option<&ActivityBits>, row: usize) -> bool {
    !disabled.is_some_and(|disabled| disabled.inactive(row))
}

impl<T: Component> WorldQuery for Option<&T> {
    type Guard<'w> = Option<(<&'w T as WorldQuery>::Guard<'w>, Option<&'w ActivityBits>)>;
    type Fetch<'q> = Option<(ReadFetch<'q, T>, Option<&'q ActivityBits>)>;
    type Item<'q> = Option<&'q T>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn required_components(_out: &mut RequiredComponents) {}

    fn init_guard(
        table: &ArchetypeTable,
        write_cursor: ChangeCursor,
        policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        let component = ComponentTypeId::of::<T>();
        table.has_component(component).then(|| {
            (
                <&T as WorldQuery>::init_guard(table, write_cursor, policy),
                optional_disabled(table, component, policy),
            )
        })
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        guard
            .as_mut()
            .map(|(guard, disabled)| (<&T as WorldQuery>::fetch_mut(guard), *disabled))
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
        match fetch {
            Some((fetch, disabled)) => {
                let (left, right) = <&T as WorldQuery>::split_fetch(fetch, left_len);
                (Some((left, disabled)), Some((right, disabled)))
            }
            None => (None, None),
        }
    }

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        fetch
            .as_mut()
            .filter(|(_, disabled)| optional_row_visible(*disabled, row))
            .map(|(fetch, _)| <&T as WorldQuery>::fetch(fetch, row))
    }
}

impl<T: Component> ReadOnlyWorldQuery for Option<&T> {
    fn fetch_shared<'q, 'w: 'q>(guard: &'q Self::Guard<'w>) -> Self::Fetch<'q> {
        guard
            .as_ref()
            .map(|(guard, disabled)| (<&T as ReadOnlyWorldQuery>::fetch_shared(guard), *disabled))
    }
}

// ---------------------------------------------------------------------------
// Option<&mut T> -- optional exclusive component reference
// ---------------------------------------------------------------------------

impl<T: Component> WorldQuery for Option<&mut T> {
    type Guard<'w> = Option<(
        <&'w mut T as WorldQuery>::Guard<'w>,
        Option<&'w ActivityBits>,
    )>;
    type Fetch<'q> = Option<(WriteFetch<'q, T>, Option<&'q ActivityBits>)>;
    type Item<'q> = Option<&'q mut T>;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn required_components(_out: &mut RequiredComponents) {}

    fn init_guard(
        table: &ArchetypeTable,
        write_cursor: ChangeCursor,
        policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        let component = ComponentTypeId::of::<T>();
        table.has_component(component).then(|| {
            (
                <&mut T as WorldQuery>::init_guard(table, write_cursor, policy),
                optional_disabled(table, component, policy),
            )
        })
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        guard
            .as_mut()
            .map(|(guard, disabled)| (<&mut T as WorldQuery>::fetch_mut(guard), *disabled))
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
        match fetch {
            Some((fetch, disabled)) => {
                let (left, right) = <&mut T as WorldQuery>::split_fetch(fetch, left_len);
                (Some((left, disabled)), Some((right, disabled)))
            }
            None => (None, None),
        }
    }

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        fetch
            .as_mut()
            .filter(|(_, disabled)| optional_row_visible(*disabled, row))
            .map(|(fetch, _)| <&mut T as WorldQuery>::fetch(fetch, row))
    }
}

// ---------------------------------------------------------------------------
// Entity -- fetch the entity handle itself
// ---------------------------------------------------------------------------

pub struct EntityFetch<'q> {
    values: &'q [acacia_core::Entity],
    base_row: usize,
}

impl WorldQuery for acacia_core::Entity {
    type Guard<'w> = &'w [acacia_core::Entity];
    type Fetch<'q> = EntityFetch<'q>;
    type Item<'q> = acacia_core::Entity;

    fn update_access(_access: &mut Access) {}

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn required_components(_out: &mut RequiredComponents) {}

    fn init_guard(
        table: &ArchetypeTable,
        _write_cursor: ChangeCursor,
        _policy: ActivityPolicyKind,
    ) -> Self::Guard<'_> {
        table.entities()
    }

    fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
        EntityFetch {
            values: guard,
            base_row: 0,
        }
    }

    fn split_fetch<'q>(
        fetch: Self::Fetch<'q>,
        left_len: usize,
    ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
        let (left, right) = fetch.values.split_at(left_len);
        (
            EntityFetch {
                values: left,
                base_row: fetch.base_row,
            },
            EntityFetch {
                values: right,
                base_row: fetch.base_row + left_len,
            },
        )
    }

    fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
        *fetch
            .values
            .get(row - fetch.base_row)
            .expect("query row is outside its entity slice")
    }
}

impl ReadOnlyWorldQuery for acacia_core::Entity {
    fn fetch_shared<'q, 'w: 'q>(guard: &'q Self::Guard<'w>) -> Self::Fetch<'q> {
        EntityFetch {
            values: guard,
            base_row: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Tuple impls (macro-generated, 0..=12 elements)
// ---------------------------------------------------------------------------

macro_rules! impl_world_query_tuple {
    () => {
        impl WorldQuery for () {
            type Guard<'w> = ();
            type Fetch<'q> = ();
            type Item<'q> = ();

            fn update_access(_access: &mut Access) {}

            fn matches_archetype(_table: &ArchetypeTable) -> bool {
                true
            }

            fn required_components(_out: &mut RequiredComponents) {}

            fn init_guard(
                _table: &ArchetypeTable,
                _write_cursor: ChangeCursor,
                _policy: ActivityPolicyKind,
            ) -> Self::Guard<'_> {
            }

            fn fetch_mut<'q, 'w: 'q>(_guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {}

            fn split_fetch<'q>(
                _fetch: Self::Fetch<'q>,
                _left_len: usize,
            ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
                ((), ())
            }

            fn fetch<'q>(_fetch: &mut Self::Fetch<'q>, _row: usize) -> Self::Item<'q> {}
        }

        impl ReadOnlyWorldQuery for () {
            fn fetch_shared<'q, 'w: 'q>(_guard: &'q Self::Guard<'w>) -> Self::Fetch<'q> {}
        }
    };
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        impl<$($name: WorldQuery),+> WorldQuery for ($($name,)+) {
            type Guard<'w> = ($($name::Guard<'w>,)+);
            type Fetch<'q> = ($($name::Fetch<'q>,)+);
            type Item<'q> = ($($name::Item<'q>,)+);

            fn update_access(access: &mut Access) {
                $($name::update_access(access);)+
            }

            fn matches_archetype(table: &ArchetypeTable) -> bool {
                $($name::matches_archetype(table))&&+
            }

            fn required_components(out: &mut RequiredComponents) {
                $($name::required_components(out);)+
            }

            fn init_guard(
                table: &ArchetypeTable,
                write_cursor: ChangeCursor,
                policy: ActivityPolicyKind,
            ) -> Self::Guard<'_> {
                ($($name::init_guard(table, write_cursor, policy),)+)
            }

            fn fetch_mut<'q, 'w: 'q>(guard: &'q mut Self::Guard<'w>) -> Self::Fetch<'q> {
                let ($($name,)+) = guard;
                ($($name::fetch_mut($name),)+)
            }

            fn split_fetch<'q>(
                fetch: Self::Fetch<'q>,
                left_len: usize,
            ) -> (Self::Fetch<'q>, Self::Fetch<'q>) {
                let ($($name,)+) = fetch;
                let ($($name,)+) = ($($name::split_fetch($name, left_len),)+);
                (($($name.0,)+), ($($name.1,)+))
            }

            #[allow(clippy::unused_unit)]
            fn fetch<'q>(fetch: &mut Self::Fetch<'q>, row: usize) -> Self::Item<'q> {
                let ($($name,)+) = fetch;
                ($($name::fetch($name, row),)+)
            }
        }

        #[allow(non_snake_case)]
        impl<$($name: ReadOnlyWorldQuery),+> ReadOnlyWorldQuery for ($($name,)+) {
            fn fetch_shared<'q, 'w: 'q>(guard: &'q Self::Guard<'w>) -> Self::Fetch<'q> {
                let ($($name,)+) = guard;
                ($($name::fetch_shared($name),)+)
            }
        }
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
