use std::marker::PhantomData;

use acacia_core::ComponentTypeId;

use super::access::Access;
use crate::archetype::ArchetypeTable;
use crate::change_detection::ChangeRead;
use crate::component::Component;

/// Trait for compile-time archetype filters applied during query iteration.
///
/// # Safety
///
/// Implementors must correctly implement `matches_archetype`. If they override
/// `matches_chunk` or `matches_row`, those implementations must not exclude a
/// row that satisfies the filter. A filter whose fetch borrows component values
/// must reject conflicting query writes in `validate_query_access` before its
/// fetch is initialized.
pub unsafe trait QueryFilter {
    type Fetch<'w>: Send + Sync;

    /// Record component change-state access performed by this filter.
    ///
    /// Archetype-only filters can leave this empty. Row filters that inspect
    /// per-component change tracking must declare component reads so the
    /// scheduler does not run them alongside writers that update those bits.
    fn update_access(_access: &mut Access) {}

    /// Reject query access that would alias references retained by this
    /// filter's per-table fetch.
    fn validate_query_access(_query_access: &Access) {}

    fn matches_archetype(table: &ArchetypeTable) -> bool;

    /// Resolve any per-table state used by chunk or row checks.
    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_>;

    fn tracks_changes() -> bool {
        false
    }

    /// Coarse per-chunk eligibility check. Returning false skips every row in
    /// the tracker-aligned chunk. The default keeps the chunk eligible.
    fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
        true
    }

    /// Per-row filter check. Returns true if this row passes.
    /// Default always returns true (archetype-level filters don't need row checks).
    fn matches_row(_fetch: &Self::Fetch<'_>, _row: usize, _read: ChangeRead) -> bool {
        true
    }
}

/// Filter: archetype must contain component T.
pub struct With<T: Component>(PhantomData<T>);

/// SAFETY: `With` correctly checks for the presence of T in the archetype.
unsafe impl<T: Component> QueryFilter for With<T> {
    type Fetch<'w> = ();

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

/// Filter: archetype must NOT contain component T.
pub struct Without<T: Component>(PhantomData<T>);

/// SAFETY: `Without` correctly checks for the absence of T in the archetype.
unsafe impl<T: Component> QueryFilter for Without<T> {
    type Fetch<'w> = ();

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        !table.has_component(ComponentTypeId::of::<T>())
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

/// Unit type: no filter (matches everything).
///
/// SAFETY: `()` matches all archetypes.
unsafe impl QueryFilter for () {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

/// Tuple filter: all filters must match (logical AND).
macro_rules! impl_query_filter_tuple {
    ($($name:ident),+) => {
        /// SAFETY: All sub-filters are checked; the overall match is their conjunction.
        #[allow(non_snake_case)]
        unsafe impl<$($name: QueryFilter),+> QueryFilter for ($($name,)+) {
            type Fetch<'w> = ($($name::Fetch<'w>,)+);

            fn matches_archetype(table: &ArchetypeTable) -> bool {
                $($name::matches_archetype(table))&&+
            }

            fn tracks_changes() -> bool {
                false $(|| $name::tracks_changes())+
            }

            fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
                ($($name::init_fetch(table),)+)
            }

            fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
                let ($($name,)+) = fetch;
                $($name::matches_chunk($name, chunk, read))&&+
            }

            fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
                let ($($name,)+) = fetch;
                $($name::matches_row($name, row, read))&&+
            }

            fn update_access(access: &mut Access) {
                $($name::update_access(access);)+
            }

            fn validate_query_access(query_access: &Access) {
                $($name::validate_query_access(query_access);)+
            }
        }
    };
}

impl_query_filter_tuple!(A);
impl_query_filter_tuple!(A, B);
impl_query_filter_tuple!(A, B, C);
impl_query_filter_tuple!(A, B, C, D);
impl_query_filter_tuple!(A, B, C, D, E);
impl_query_filter_tuple!(A, B, C, D, E, F);

// ---------------------------------------------------------------------------
// Changed<T> -- row-level filter: rows changed after the reader cursor
// ---------------------------------------------------------------------------

/// Filter: only include rows where component T changed since this system's
/// previous observation.
///
/// This filter requires the archetype to contain T, and then checks the
/// per-row change version written by mutable access.
pub struct Changed<T: Component> {
    _marker: PhantomData<T>,
}

pub struct ChangeFilterFetch<'w> {
    trackers: &'w crate::change_detection::ComponentChangeTrackers,
}

/// SAFETY: `Changed` correctly reports archetype-level and row-level filter behaviour.
unsafe impl<T: Component + 'static> QueryFilter for Changed<T> {
    type Fetch<'w> = ChangeFilterFetch<'w>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn tracks_changes() -> bool {
        true
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        ChangeFilterFetch {
            trackers: table
                .change_trackers(ComponentTypeId::of::<T>())
                .expect("changed filter matched an archetype without change state"),
        }
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        fetch.trackers.changed_chunk_may_match(chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        read.contains(fetch.trackers.get(row).changed)
    }
}

// ---------------------------------------------------------------------------
// Added<T> -- row-level filter: rows added after the reader cursor
// ---------------------------------------------------------------------------

/// Filter: only include rows where component T was added since this system's
/// previous observation.
///
/// This covers both initial spawn and archetype moves caused by inserting a
/// new component. Retained components keep their original addition version
/// across archetype moves.
pub struct Added<T: Component> {
    _marker: PhantomData<T>,
}

/// SAFETY: `Added` correctly reports archetype-level and row-level filter behaviour.
unsafe impl<T: Component + 'static> QueryFilter for Added<T> {
    type Fetch<'w> = ChangeFilterFetch<'w>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn tracks_changes() -> bool {
        true
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        ChangeFilterFetch {
            trackers: table
                .change_trackers(ComponentTypeId::of::<T>())
                .expect("added filter matched an archetype without change state"),
        }
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        fetch.trackers.added_chunk_may_match(chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        read.contains(fetch.trackers.get(row).added)
    }
}

#[cfg(test)]
mod tests {
    use acacia_core::ArchetypeId;

    use super::*;
    use crate::change_detection::ChangeCursor;

    struct Eligible;
    struct Ineligible;

    unsafe impl QueryFilter for Eligible {
        type Fetch<'w> = ();

        fn matches_archetype(_table: &ArchetypeTable) -> bool {
            true
        }

        fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

        fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
            true
        }
    }

    unsafe impl QueryFilter for Ineligible {
        type Fetch<'w> = ();

        fn matches_archetype(_table: &ArchetypeTable) -> bool {
            true
        }

        fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}

        fn matches_chunk(_fetch: &Self::Fetch<'_>, _chunk: usize, _read: ChangeRead) -> bool {
            false
        }
    }

    #[test]
    fn tuple_chunk_eligibility_is_a_conjunction() {
        let archetypes = crate::archetype::Archetypes::new();
        let table = archetypes.get(ArchetypeId::EMPTY);
        let read = ChangeRead::new(ChangeCursor::START, ChangeCursor::START);
        let eligible = <(Eligible, Eligible)>::init_fetch(table);
        let left_ineligible = <(Eligible, Ineligible)>::init_fetch(table);
        let right_ineligible = <(Ineligible, Eligible)>::init_fetch(table);

        assert!(<(Eligible, Eligible)>::matches_chunk(&eligible, 0, read));
        assert!(!<(Eligible, Ineligible)>::matches_chunk(
            &left_ineligible,
            0,
            read
        ));
        assert!(!<(Ineligible, Eligible)>::matches_chunk(
            &right_ineligible,
            0,
            read
        ));
    }
}
