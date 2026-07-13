use acacia_core::ComponentTypeId;

use super::access::Access;
use crate::archetype::ArchetypeTable;
use crate::blob_vec::BlobVec;
use crate::change_detection::{ChangeCursor, ComponentChangeTrackers};
use crate::component::Component;

/// Trait for types that can be fetched from archetype tables during a query.
///
/// # Safety
///
/// Implementors must correctly report their access in `update_access`,
/// and `fetch` must only access data consistent with that access report.
pub unsafe trait WorldQuery {
    type Fetch<'w>: Send + Sync;
    type Item<'w>;

    /// Record what this query reads/writes.
    fn update_access(access: &mut Access);

    /// Return true if this archetype table can satisfy this query.
    fn matches_archetype(table: &ArchetypeTable) -> bool;

    /// Initialize the fetch state for a specific archetype table.
    ///
    /// # Safety
    ///
    /// The table must match (i.e., `matches_archetype` returned true).
    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_>;

    /// Fetch the item at the given row.
    ///
    /// # Safety
    ///
    /// `row` must be in bounds, and the caller must ensure no aliasing violations.
    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w>;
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

unsafe impl<T: Component> WorldQuery for &T {
    type Fetch<'w> = &'w BlobVec;
    type Item<'w> = &'w T;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        table
            .get_column(ComponentTypeId::of::<T>())
            .expect("matches_archetype was true but column not found")
    }

    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        &*((*fetch).get(row) as *const T)
    }
}

// SAFETY: &T only produces shared references.
unsafe impl<T: Component> ReadOnlyWorldQuery for &T {}

// ---------------------------------------------------------------------------
// &mut T -- exclusive component reference
// ---------------------------------------------------------------------------

/// Fetch state for `&mut T` queries. Holds a raw pointer to the `BlobVec`
/// to allow mutable access without requiring `&mut ArchetypeTable`.
///
/// # Safety
///
/// The scheduler must guarantee that no other system or query concurrently
/// reads or writes the same component column.
pub struct WriteFetch {
    blob: *const BlobVec,
    change_trackers: *const ComponentChangeTrackers,
    write_cursor: ChangeCursor,
}

/// SAFETY: The scheduler guarantees that no other system is reading or writing
/// the same component concurrently when WriteFetch is used.
unsafe impl Send for WriteFetch {}

/// SAFETY: See Send impl above.
unsafe impl Sync for WriteFetch {}

unsafe impl<T: Component> WorldQuery for &mut T {
    type Fetch<'w> = WriteFetch;
    type Item<'w> = &'w mut T;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        table.has_component(ComponentTypeId::of::<T>())
    }

    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        let blob = table
            .get_column(ComponentTypeId::of::<T>())
            .expect("matches_archetype was true but column not found");
        let change_trackers = table
            .change_trackers(ComponentTypeId::of::<T>())
            .expect("matches_archetype was true but change tracker not found");
        WriteFetch {
            blob: blob as *const BlobVec,
            change_trackers,
            write_cursor,
        }
    }

    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        // SAFETY: Access the data through the raw pointer directly, without
        // creating an intermediate &BlobVec, to avoid Stacked Borrows violations.
        // The scheduler guarantees exclusive access to this component column.
        (*fetch.change_trackers).mark_changed(row, fetch.write_cursor);
        let ptr = (*fetch.blob).get(row);
        &mut *(ptr as *mut T)
    }
}

// ---------------------------------------------------------------------------
// Option<&T> -- optional shared component reference
// ---------------------------------------------------------------------------

unsafe impl<T: Component> WorldQuery for Option<&T> {
    type Fetch<'w> = Option<&'w BlobVec>;
    type Item<'w> = Option<&'w T>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        table.get_column(ComponentTypeId::of::<T>())
    }

    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch.map(|blob| &*(blob.get(row) as *const T))
    }
}

// SAFETY: Option<&T> only produces shared references.
unsafe impl<T: Component> ReadOnlyWorldQuery for Option<&T> {}

// ---------------------------------------------------------------------------
// Option<&mut T> -- optional exclusive component reference
// ---------------------------------------------------------------------------

/// Fetch state for `Option<&mut T>` queries.
pub struct OptionWriteFetch {
    blob: Option<*const BlobVec>,
    change_trackers: Option<*const ComponentChangeTrackers>,
    write_cursor: ChangeCursor,
}

/// SAFETY: Same guarantees as WriteFetch -- scheduler ensures exclusivity.
unsafe impl Send for OptionWriteFetch {}

/// SAFETY: See Send impl above.
unsafe impl Sync for OptionWriteFetch {}

unsafe impl<T: Component> WorldQuery for Option<&mut T> {
    type Fetch<'w> = OptionWriteFetch;
    type Item<'w> = Option<&'w mut T>;

    fn update_access(access: &mut Access) {
        access.add_component_write(ComponentTypeId::of::<T>());
    }

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        let blob = table
            .get_column(ComponentTypeId::of::<T>())
            .map(|b| b as *const BlobVec);
        let change_trackers = table
            .change_trackers(ComponentTypeId::of::<T>())
            .map(|trackers| trackers as *const ComponentChangeTrackers);
        OptionWriteFetch {
            blob,
            change_trackers,
            write_cursor,
        }
    }

    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch.blob.map(|blob_ptr| {
            // SAFETY: Access through raw pointer without intermediate &BlobVec
            // to avoid Stacked Borrows violations.
            if let Some(trackers) = fetch.change_trackers {
                (*trackers).mark_changed(row, fetch.write_cursor);
            }
            let ptr = (*blob_ptr).get(row);
            &mut *(ptr as *mut T)
        })
    }
}

// ---------------------------------------------------------------------------
// Entity -- fetch the entity handle itself
// ---------------------------------------------------------------------------

unsafe impl WorldQuery for acacia_core::Entity {
    type Fetch<'w> = &'w [acacia_core::Entity];
    type Item<'w> = acacia_core::Entity;

    fn update_access(_access: &mut Access) {}

    fn matches_archetype(_table: &ArchetypeTable) -> bool {
        true
    }

    unsafe fn init_fetch(table: &ArchetypeTable, _write_cursor: ChangeCursor) -> Self::Fetch<'_> {
        table.entities()
    }

    unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
        fetch[row]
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

            unsafe fn fetch<'w>(_fetch: &Self::Fetch<'w>, _row: usize) -> Self::Item<'w> {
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

            #[allow(clippy::unused_unit)]
            unsafe fn fetch<'w>(fetch: &Self::Fetch<'w>, row: usize) -> Self::Item<'w> {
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
