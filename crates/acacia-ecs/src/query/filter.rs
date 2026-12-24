use core::marker::PhantomData;

use acacia_core::ComponentTypeId;

use super::access::Access;
#[cfg(doc)]
use super::policy::Active;
use super::policy::{ActivityPolicy, IncludeInactive, QueryPolicy};
use crate::archetype::{ActivityBits, ArchetypeTable};
use crate::change_detection::{ChangeRead, ComponentChangeTrackers};
use crate::component::Component;

/// Trait for compile-time archetype filters applied during query iteration.
///
/// A filter is valid under the activity policies `P` it implements the trait
/// for, so a filter that only makes sense for one policy fails to compile
/// under the other.
pub trait QueryFilter<P: QueryPolicy> {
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

    /// Whether any row of the table can pass. Returning false skips the
    /// table. The default keeps it eligible.
    fn matches_any_row(_fetch: &Self::Fetch<'_>, _read: ChangeRead) -> bool {
        true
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

/// The enable track of `component` that filters under `P` consult: only
/// [`Active`] treats a disabled component as absent. `None` under
/// [`IncludeInactive`] or when the table lacks the column.
fn enable_track<P: QueryPolicy>(table: &ArchetypeTable, component: ComponentTypeId) -> Option<&ActivityBits> {
    if P::KIND != ActivityPolicy::Active {
        return None;
    }
    table.change_trackers(component).map(ComponentChangeTrackers::activity)
}

/// Filter: the row has component T. Under [`Active`], T must also be
/// enabled.
pub struct With<T: Component>(PhantomData<T>);

impl<P: QueryPolicy, T: Component> QueryFilter<P> for With<T> {
    type Fetch<'w> = Option<&'w ActivityBits>;

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        enable_track::<P>(table, ComponentTypeId::of::<T>())
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, _read: ChangeRead) -> bool {
        !fetch.is_some_and(|disabled| disabled.chunk_inactive(chunk))
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, _read: ChangeRead) -> bool {
        !fetch.is_some_and(|disabled| disabled.inactive(row))
    }
}

/// Filter: the row does not have component T. Under [`Active`], a disabled
/// T counts as absent.
pub struct Without<T: Component>(PhantomData<T>);

impl<P: QueryPolicy, T: Component> QueryFilter<P> for Without<T> {
    type Fetch<'w> = Option<&'w ActivityBits>;

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        P::KIND == ActivityPolicy::Active || !table.has_component(ComponentTypeId::of::<T>())
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        enable_track::<P>(table, ComponentTypeId::of::<T>())
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, _read: ChangeRead) -> bool {
        fetch.is_none_or(|disabled| disabled.chunk_any_inactive(chunk))
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, _read: ChangeRead) -> bool {
        fetch.is_none_or(|disabled| disabled.inactive(row))
    }
}

/// Unit type: no filter (matches everything).
impl<P: QueryPolicy> QueryFilter<P> for () {
    type Fetch<'w> = ();

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    fn init_fetch(_table: &ArchetypeTable) -> Self::Fetch<'_> {}
}

/// Tuple filter: all filters must match (logical AND).
macro_rules! impl_query_filter_tuple {
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        impl<P: QueryPolicy, $($name: QueryFilter<P>),+> QueryFilter<P> for ($($name,)+) {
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

            fn matches_any_row(fetch: &Self::Fetch<'_>, read: ChangeRead) -> bool {
                let ($($name,)+) = fetch;
                $($name::matches_any_row($name, read))&&+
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
/// per-row change version a write sets. Under [`Active`], T must
/// be enabled, and a row whose T became active (the row became active with T
/// enabled, or T was enabled on an active row) also counts as changed: the
/// system skipped it while it was inactive, so its current values are unseen.
pub struct Changed<T: Component> {
    _marker: PhantomData<T>,
}

pub struct ChangeFilterFetch<'w> {
    trackers: &'w ComponentChangeTrackers,
}

impl<'w> ChangeFilterFetch<'w> {
    fn new(table: &'w ArchetypeTable, type_id: ComponentTypeId) -> Self {
        Self {
            trackers: table
                .change_trackers(type_id)
                .expect("change filter matched an archetype without change state"),
        }
    }

    fn activated_may_match<P: QueryPolicy>(&self, read: ChangeRead) -> bool {
        P::KIND == ActivityPolicy::Active && self.trackers.activity().activated_may_match(read)
    }

    fn activated_chunk_may_match<P: QueryPolicy>(&self, chunk: usize, read: ChangeRead) -> bool {
        P::KIND == ActivityPolicy::Active && self.trackers.activity().activated_chunk_may_match(chunk, read)
    }

    /// Whether `P` sees the row's T at all: under [`Active`], T is enabled.
    fn visible<P: QueryPolicy>(&self, row: usize) -> bool {
        P::KIND != ActivityPolicy::Active || !self.trackers.activity().inactive(row)
    }

    fn activated<P: QueryPolicy>(&self, row: usize, read: ChangeRead) -> bool {
        P::KIND == ActivityPolicy::Active && read.contains(self.trackers.activity().activation(row).activated)
    }
}

impl<P: QueryPolicy, T: Component + 'static> QueryFilter<P> for Changed<T> {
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
        ChangeFilterFetch::new(table, ComponentTypeId::of::<T>())
    }

    fn matches_any_row(fetch: &Self::Fetch<'_>, read: ChangeRead) -> bool {
        fetch.trackers.changed_may_match(read) || fetch.activated_may_match::<P>(read)
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        fetch.trackers.changed_chunk_may_match(chunk, read) || fetch.activated_chunk_may_match::<P>(chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        fetch.visible::<P>(row) && (read.contains(fetch.trackers.get(row).changed) || fetch.activated::<P>(row, read))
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
/// across archetype moves. Under [`Active`], T must be enabled, and a row
/// whose T became active also counts as added, so first-seen setup reruns on
/// enable.
pub struct Added<T: Component> {
    _marker: PhantomData<T>,
}

impl<P: QueryPolicy, T: Component + 'static> QueryFilter<P> for Added<T> {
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
        ChangeFilterFetch::new(table, ComponentTypeId::of::<T>())
    }

    fn matches_any_row(fetch: &Self::Fetch<'_>, read: ChangeRead) -> bool {
        fetch.trackers.added_may_match(read) || fetch.activated_may_match::<P>(read)
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        fetch.trackers.added_chunk_may_match(chunk, read) || fetch.activated_chunk_may_match::<P>(chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        fetch.visible::<P>(row) && (read.contains(fetch.trackers.get(row).added) || fetch.activated::<P>(row, read))
    }
}

// ---------------------------------------------------------------------------
// Deactivated<T> -- row-level filter: T became inactive after the cursor
// ---------------------------------------------------------------------------

/// Filter: only include rows whose component T became inactive since this
/// system's previous observation and is still inactive: the row left the
/// hierarchy's active set with T enabled, or T was disabled on an active row.
///
/// When T is toggled off and on within one observation window, the latest
/// state wins: it matches `Added`/`Changed` under [`Active`] and not this
/// filter. Only [`IncludeInactive`] queries accept it, since [`Active`] never
/// visits inactive rows. Despawned entities have no row; teardown for them
/// goes through removal observers.
pub struct Deactivated<T: Component> {
    _marker: PhantomData<T>,
}

impl<T: Component + 'static> QueryFilter<IncludeInactive> for Deactivated<T> {
    type Fetch<'w> = &'w ActivityBits;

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
        table
            .change_trackers(ComponentTypeId::of::<T>())
            .expect("deactivation filter matched an archetype without change state")
            .activity()
    }

    fn matches_any_row(fetch: &Self::Fetch<'_>, read: ChangeRead) -> bool {
        fetch.deactivated_may_match(read)
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, read: ChangeRead) -> bool {
        fetch.deactivated_chunk_may_match(chunk, read)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, read: ChangeRead) -> bool {
        let activation = fetch.activation(row);
        read.contains(activation.deactivated) && activation.deactivated > activation.activated
    }
}

#[cfg(test)]
#[path = "../tests/query/filter/mod.rs"]
mod tests;
