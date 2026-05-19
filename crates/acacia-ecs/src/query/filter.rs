use std::marker::PhantomData;

use acacia_core::ComponentTypeId;

use super::access::Access;
use crate::archetype::ArchetypeTable;
use crate::change_detection::{AtomicBitVec, ConsumerId};
use crate::component::Component;

/// Trait for compile-time archetype filters applied during query iteration.
///
/// # Safety
///
/// Implementors must correctly implement `matches_archetype`. If they override
/// `matches_row`, that implementation must also be correct.
pub unsafe trait QueryFilter {
    /// Record component/change-bit access performed by this filter.
    ///
    /// Archetype-only filters can leave this empty. Row filters that inspect
    /// per-component change tracking must declare component reads so the
    /// scheduler does not run them alongside writers that update those bits.
    fn update_access(_access: &mut Access) {}

    fn matches_archetype(table: &ArchetypeTable) -> bool;

    /// Per-row filter check. Returns true if this row passes.
    /// Default always returns true (archetype-level filters don't need row checks).
    /// `consumer` is `None` for ad-hoc queries (testing API) and `Some` for system queries.
    fn matches_row(_table: &ArchetypeTable, _row: usize, _consumer: Option<ConsumerId>) -> bool {
        true
    }
}

/// Filter: archetype must contain component T.
pub struct With<T: Component>(PhantomData<T>);

/// SAFETY: `With` correctly checks for the presence of T in the archetype.
unsafe impl<T: Component> QueryFilter for With<T> {
    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }
}

/// Filter: archetype must NOT contain component T.
pub struct Without<T: Component>(PhantomData<T>);

/// SAFETY: `Without` correctly checks for the absence of T in the archetype.
unsafe impl<T: Component> QueryFilter for Without<T> {
    fn matches_archetype(table: &ArchetypeTable) -> bool {
        !table.has_component(ComponentTypeId::of::<T>())
    }
}

/// Unit type: no filter (matches everything).
///
/// SAFETY: `()` matches all archetypes.
unsafe impl QueryFilter for () {
    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }
}

/// Tuple filter: all filters must match (logical AND).
macro_rules! impl_query_filter_tuple {
    ($($name:ident),+) => {
        /// SAFETY: All sub-filters are checked; the overall match is their conjunction.
        unsafe impl<$($name: QueryFilter),+> QueryFilter for ($($name,)+) {
            fn matches_archetype(table: &ArchetypeTable) -> bool {
                $($name::matches_archetype(table))&&+
            }

            fn matches_row(table: &ArchetypeTable, row: usize, consumer: Option<ConsumerId>) -> bool {
                $($name::matches_row(table, row, consumer))&&+
            }

            fn update_access(access: &mut Access) {
                $($name::update_access(access);)+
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
// Changed<T> -- row-level filter: only rows whose dirty bit is set
// ---------------------------------------------------------------------------

/// Filter: only include rows where component T was mutably accessed this frame.
///
/// This filter requires the archetype to contain T, and then checks the
/// per-row dirty bit set by `&mut T` queries.
pub struct Changed<T: Component> {
    _marker: PhantomData<T>,
}

/// SAFETY: `Changed` correctly reports archetype-level and row-level filter behaviour.
unsafe impl<T: Component + 'static> QueryFilter for Changed<T> {
    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn matches_row(table: &ArchetypeTable, row: usize, consumer: Option<ConsumerId>) -> bool {
        if let Some(cid) = consumer {
            table
                .dirty_bits(ComponentTypeId::of::<T>(), cid)
                .is_some_and(|bv: &AtomicBitVec| bv.test(row))
        } else {
            // No consumer: check if ANY consumer's bit is set (ad-hoc query fallback).
            table
                .dirty_bits_all(ComponentTypeId::of::<T>())
                .is_some_and(|bitvecs| bitvecs.iter().any(|bv| bv.test(row)))
        }
    }
}

// ---------------------------------------------------------------------------
// Added<T> -- row-level filter: only rows added this frame
// ---------------------------------------------------------------------------

/// Filter: only include rows where component T was added this frame.
///
/// This covers both initial spawn and archetype moves caused by inserting a
/// new component. The added bit is set in `push_row` and cleared at the end
/// of each phase alongside dirty bits.
pub struct Added<T: Component> {
    _marker: PhantomData<T>,
}

/// SAFETY: `Added` correctly reports archetype-level and row-level filter behaviour.
unsafe impl<T: Component + 'static> QueryFilter for Added<T> {
    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    fn matches_row(table: &ArchetypeTable, row: usize, consumer: Option<ConsumerId>) -> bool {
        if let Some(cid) = consumer {
            table
                .added_bits(ComponentTypeId::of::<T>(), cid)
                .is_some_and(|bv: &AtomicBitVec| bv.test(row))
        } else {
            // No consumer: check if ANY consumer's bit is set (ad-hoc query fallback).
            table
                .added_bits_all(ComponentTypeId::of::<T>())
                .is_some_and(|bitvecs| bitvecs.iter().any(|bv| bv.test(row)))
        }
    }
}
