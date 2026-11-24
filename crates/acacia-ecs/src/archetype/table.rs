use acacia_core::__private::collections::HashMap;
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use alloc::vec::Vec;

use acacia_core::{ArchetypeId, ComponentTypeId, Entity};

use super::activity::{ActivityBits, RowActivation};
use crate::borrow::{Borrow, BorrowMut};
use crate::change_detection::{
    CHANGE_CHUNK_ROWS, ChangeClock, ChangeCursor, ComponentChangeTrackers, RowChange,
};
use crate::column::{
    ByteColumn, ColumnCell, ColumnRegistration, ColumnSet, ComponentColumn, ComponentSlot,
    ComponentSlotMut, ComponentSource, OwnedColumn, SplitBorrow, TypedColumn,
};
use crate::disable::Disabled;
use crate::query::ActivityPolicyKind;

/// A table that stores all entities sharing the exact same set of component
/// types. Storage is SoA (Structure of Arrays): each component type occupies
/// its own contiguous column, and all columns are kept in lockstep with the
/// `entities` vec.
pub struct ArchetypeTable {
    pub(super) enableable: Vec<ComponentTypeId>,
    pub(super) id: ArchetypeId,
    /// Sorted list of component types that define this archetype's identity.
    pub(super) component_types: Vec<ComponentTypeId>,
    /// Entity handles, one per row. `entities[row]` owns the data at `columns[*][row]`.
    pub(super) entities: Vec<Entity>,
    /// Component data columns, keyed by component type. This map and
    /// `changes` are read on every by-id component access, so they keep
    /// hashbrown's default hasher on every build; std's SipHash was most of
    /// the cost of such a read.
    pub(super) columns: hashbrown::HashMap<ComponentTypeId, ColumnCell>,
    /// Per-component row versions. Storage is fixed per row and does not grow
    /// with the number of systems or external change readers.
    pub(super) changes: hashbrown::HashMap<ComponentTypeId, ComponentChangeTrackers>,
    /// Per-row hierarchy activity, kept in lockstep with `entities`.
    pub(super) activity: ActivityBits,
}

impl ArchetypeTable {
    /// Create a new, empty table for the given archetype id and component types.
    ///
    pub(super) fn new(
        id: ArchetypeId,
        component_type_ids: &[ComponentTypeId],
        registrations: &HashMap<ComponentTypeId, ColumnRegistration>,
    ) -> Self {
        let mut component_types = component_type_ids.to_vec();
        component_types.sort_unstable();

        let columns = component_types
            .iter()
            .map(|type_id| {
                let registration = registrations.get(type_id).unwrap_or_else(|| {
                    panic!("component type {type_id:?} has no column registration")
                });
                let column = registration.create(*type_id);
                assert_eq!(
                    column.get().component_type_id(),
                    *type_id,
                    "component column constructor returned the wrong type id"
                );
                (*type_id, ColumnCell::new(column))
            })
            .collect();

        let changes = component_types
            .iter()
            .map(|type_id| (*type_id, ComponentChangeTrackers::new()))
            .collect();

        let enableable = component_types
            .iter()
            .copied()
            .filter(|id| registrations.get(id).expect("registered column").enableable)
            .collect();
        Self {
            enableable,
            id,
            component_types,
            entities: Vec::new(),
            columns,
            changes,
            activity: ActivityBits::default(),
        }
    }

    /// Return this table's archetype id.
    #[inline]
    pub fn id(&self) -> ArchetypeId {
        self.id
    }

    /// Return the sorted set of component types that define this archetype.
    #[inline]
    pub fn component_types(&self) -> &[ComponentTypeId] {
        &self.component_types
    }

    /// Return the number of entities (rows) currently stored.
    #[inline]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Return `true` if no entities are stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Return the slice of entity handles, indexed by row.
    #[inline]
    pub(crate) fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// Iterate over every row with its entity, active or not. Read
    /// components under an activity policy through a query instead.
    pub fn rows(&self) -> impl Iterator<Item = (usize, Entity)> + '_ {
        self.entities.iter().copied().enumerate()
    }

    /// The rows visited under `policy`: [`Active`](crate::Active) yields
    /// nothing from a table of entities that are disabled themselves and
    /// skips rows inactive through an ancestor.
    fn visited_rows(
        &self,
        policy: ActivityPolicyKind,
    ) -> impl Iterator<Item = (usize, Entity)> + '_ {
        let active_only = policy == ActivityPolicyKind::Active;
        let len = if active_only && self.is_self_disabled() {
            0
        } else {
            self.len()
        };
        (0..len.div_ceil(CHANGE_CHUNK_ROWS))
            .filter(move |&chunk| !active_only || !self.activity.chunk_inactive(chunk))
            .flat_map(move |chunk| {
                let start = chunk * CHANGE_CHUNK_ROWS;
                start..(start + CHANGE_CHUNK_ROWS).min(len)
            })
            .filter(move |&row| !active_only || !self.activity.inactive(row))
            .map(move |row| (row, self.entities[row]))
    }

    /// Iterate over the rows whose `component` is visited under `policy`:
    /// the rows `policy` visits, minus the rows where `component` is disabled
    /// under [`Active`](crate::Active). Yields nothing without the column.
    pub(crate) fn component_rows(
        &self,
        component: ComponentTypeId,
        policy: impl Into<ActivityPolicyKind>,
    ) -> impl Iterator<Item = (usize, Entity)> + '_ {
        let policy = policy.into();
        let active_only = policy == ActivityPolicyKind::Active;
        let track = self
            .changes
            .get(&component)
            .map(|trackers| trackers.activity());
        track.into_iter().flat_map(move |track| {
            self.visited_rows(policy)
                .filter(move |&(row, _)| !active_only || !track.inactive(row))
        })
    }

    /// Push a new row: append `entity` to the entity list and push the
    /// corresponding component data into each column.
    ///
    /// `component_data` must contain exactly one entry for each component type
    /// in this archetype; extra or missing types will cause a panic.
    ///
    /// Returns the row index of the newly inserted entity.
    ///
    pub(super) fn push_row(
        &mut self,
        entity: Entity,
        component_data: &mut [&mut dyn ComponentSource],
        change_data: &[(ComponentTypeId, RowChange)],
    ) -> usize {
        assert_eq!(
            component_data.len(),
            self.component_types.len(),
            "component_data length ({}) does not match archetype column count ({})",
            component_data.len(),
            self.component_types.len(),
        );
        assert_eq!(
            change_data.len(),
            self.component_types.len(),
            "change_data length ({}) does not match archetype column count ({})",
            change_data.len(),
            self.component_types.len(),
        );

        let row = self.entities.len();
        self.entities.push(entity);

        for source in component_data {
            let type_id = source.type_id();
            let col = self
                .columns
                .get_mut(&type_id)
                .unwrap_or_else(|| panic!("component type {:?} not found in archetype", type_id));
            source.push_into(col.get_mut());
        }

        for (type_id, change) in change_data {
            self.changes
                .get_mut(type_id)
                .unwrap_or_else(|| panic!("component type {:?} has no change tracker", type_id))
                .push(*change);
        }
        self.activity.push(false, RowActivation::default());

        row
    }

    /// Remove the entity at `row` using swap-remove across all columns.
    ///
    /// Returns the entity that was swapped into the vacated slot (the entity
    /// that previously occupied the last row), or `None` if the removed entity
    /// was already the last row.
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    pub(super) fn swap_remove_row(&mut self, row: usize) -> Option<Entity> {
        let last = self.entities.len().checked_sub(1).expect("table is empty");

        self.entities.swap(row, last);
        self.entities.pop();

        let mut first_panic = None;
        for col in self.columns.values_mut() {
            let result = catch_unwind(AssertUnwindSafe(|| {
                col.get_mut().swap_remove(row);
            }));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }

        for trackers in self.changes.values_mut() {
            trackers.swap_remove(row);
        }
        self.activity.swap_remove(row);

        if let Some(payload) = first_panic {
            resume_unwind(payload);
        }

        if row == last {
            None
        } else {
            Some(self.entities[row])
        }
    }

    /// Return a shared erased column for raw-id APIs.
    #[inline]
    pub(crate) fn get_column<'a>(
        &'a self,
        type_id: ComponentTypeId,
    ) -> Option<Borrow<'a, dyn ComponentColumn + 'a>> {
        let column = self.columns.get(&type_id)?.borrow();
        Some(Borrow::map(column, |column| column.get()))
    }

    #[inline]
    pub(crate) fn get_owned_column(
        &self,
        type_id: ComponentTypeId,
    ) -> Option<Borrow<'_, OwnedColumn>> {
        self.columns.get(&type_id).map(ColumnCell::borrow)
    }

    /// The exclusive twin of [`get_owned_column`](Self::get_owned_column): the
    /// column's write guard, taken through the cell so an overlapping borrow
    /// raises the cell's designed panic. `None` when the table lacks the
    /// column, decided before any guard is taken.
    #[inline]
    pub(crate) fn get_owned_column_mut(
        &self,
        type_id: ComponentTypeId,
    ) -> Option<BorrowMut<'_, OwnedColumn>> {
        self.columns.get(&type_id).map(ColumnCell::borrow_mut)
    }

    #[inline]
    pub(crate) fn column_and_changes_mut(
        &mut self,
        type_id: ComponentTypeId,
    ) -> Option<(&mut OwnedColumn, &mut ComponentChangeTrackers)> {
        let column = self.columns.get_mut(&type_id)?.owned_mut();
        let trackers = self
            .changes
            .get_mut(&type_id)
            .expect("component column must have change trackers");
        Some((column, trackers))
    }

    /// Return the base pointer and item size for a shared erased column.
    ///
    /// The pointer remains valid only while this table is not structurally
    /// mutated. Obtaining it does not grant permission to mutate the column.
    #[inline]
    pub fn column_raw_parts(&self, type_id: ComponentTypeId) -> Option<(*const u8, usize)> {
        self.columns.get(&type_id).map(ColumnCell::raw_parts)
    }

    #[inline]
    pub(crate) fn column_ptr_at(&self, type_id: ComponentTypeId, row: usize) -> Option<*const u8> {
        self.columns.get(&type_id).map(|column| column.ptr_at(row))
    }

    #[inline]
    pub(crate) fn column_ptr_at_mut(
        &mut self,
        type_id: ComponentTypeId,
        row: usize,
    ) -> Option<*mut u8> {
        self.columns
            .get_mut(&type_id)
            .map(|column| column.ptr_at_mut(row))
    }

    /// Run `f` on row `row` of `type_id`'s column while holding that column's
    /// exclusive guard. The guard is taken before `f` starts and released only
    /// after it returns, so every projection of the slot is backed by a live
    /// borrow for the closure's whole duration: a nested borrow of the same
    /// column panics naming the cell, exactly as `borrow_mut` does. `None` when
    /// the column is absent; `f` does not run in that case.
    #[inline]
    pub(crate) fn with_column_slot_mut<R>(
        &self,
        type_id: ComponentTypeId,
        row: usize,
        f: impl FnOnce(ComponentSlotMut<'_>) -> R,
    ) -> Option<R> {
        let column = self.columns.get(&type_id)?;
        let mut guard = column.borrow_mut();
        Some(f(ComponentSlotMut::new(guard.get_mut(), row)))
    }

    /// Run `f` on row `row` across every column of `set`, holding an exclusive
    /// guard on each write column and a shared guard on each read column the
    /// table has. Every guard is taken before `f` starts and released only
    /// after it returns, so a nested borrow of any held column from inside `f`
    /// panics naming the cell, exactly as `borrow_mut` does, while a column
    /// outside the set stays borrowable. `None` when a write column is absent,
    /// decided before the first guard is taken; `f` does not run in that case.
    /// A read column the table lacks simply has no slot in the view.
    pub(crate) fn with_column_set<R>(
        &self,
        set: &ColumnSet,
        row: usize,
        f: impl FnOnce(SplitBorrow<'_>) -> R,
    ) -> Option<R> {
        let write_cells = set
            .writes()
            .iter()
            .map(|type_id| self.columns.get(type_id))
            .collect::<Option<Vec<&ColumnCell>>>()?;
        let mut write_guards: Vec<_> = set
            .writes()
            .iter()
            .zip(write_cells)
            .map(|(type_id, cell)| (*type_id, cell.borrow_mut()))
            .collect();
        let read_guards: Vec<_> = set
            .reads()
            .iter()
            .filter_map(|type_id| {
                self.columns
                    .get(type_id)
                    .map(|cell| (*type_id, cell.borrow()))
            })
            .collect();
        let view = SplitBorrow::new(
            write_guards
                .iter_mut()
                .map(|(type_id, guard)| (*type_id, ComponentSlotMut::new(guard.get_mut(), row)))
                .collect(),
            read_guards
                .iter()
                .map(|(type_id, guard)| (*type_id, ComponentSlot::new(guard.get(), row)))
                .collect(),
        );
        Some(f(view))
    }

    #[inline]
    pub(crate) fn typed_slice<T: 'static>(&self) -> Option<Borrow<'_, [T]>> {
        self.typed_slice_by_id(ComponentTypeId::of::<T>())
    }

    #[inline]
    pub(crate) fn borrow_typed_slice<T: 'static>(&self) -> Option<Borrow<'_, [T]>> {
        let column = self.columns.get(&ComponentTypeId::of::<T>())?.borrow();
        Some(Borrow::map(column, |column| {
            column
                .get()
                .as_any()
                .downcast_ref::<TypedColumn<T>>()
                .expect("typed component id resolved to a non-typed column")
                .as_slice()
        }))
    }

    #[inline]
    pub(crate) fn typed_slice_by_id<T: 'static>(
        &self,
        type_id: ComponentTypeId,
    ) -> Option<Borrow<'_, [T]>> {
        let column = self.columns.get(&type_id)?.borrow();
        Some(Borrow::map(column, |column| {
            column
                .get()
                .as_any()
                .downcast_ref::<TypedColumn<T>>()
                .expect("typed component id resolved to a non-typed column")
                .as_slice()
        }))
    }

    #[inline]
    pub(crate) fn byte_slice_by_id(
        &self,
        type_id: ComponentTypeId,
        row: usize,
    ) -> Option<Borrow<'_, [u8]>> {
        let column = self.columns.get(&type_id)?.borrow();
        Borrow::try_map(column, |column| {
            column
                .get()
                .as_any()
                .downcast_ref::<ByteColumn>()
                .map(|values| values.row(row))
        })
        .ok()
    }

    #[inline]
    pub(crate) fn typed_slice_mut_by_id<T: 'static>(
        &mut self,
        type_id: ComponentTypeId,
    ) -> Option<&mut [T]> {
        self.columns
            .get_mut(&type_id)?
            .get_mut()
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .map(TypedColumn::as_mut_slice)
    }

    /// Overwrite `component` on `rows`, marking each one changed at `cursor`.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn write_rows<T: Copy + 'static>(
        &mut self,
        component: ComponentTypeId,
        rows: &[(usize, T)],
        cursor: ChangeCursor,
    ) {
        let trackers = self
            .changes
            .get(&component)
            .expect("component change tracker must exist");
        let column = self
            .columns
            .get_mut(&component)
            .expect("rows are written only in tables that store the component")
            .get_mut()
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .expect("typed component id resolved to a non-typed column")
            .as_mut_slice();
        for &(row, value) in rows {
            column[row] = value;
            trackers.mark_changed(row, cursor);
        }
    }

    #[inline]
    pub(crate) fn borrow_typed_slice_mut<T: 'static>(&self) -> Option<BorrowMut<'_, [T]>> {
        let column = self.columns.get(&ComponentTypeId::of::<T>())?.borrow_mut();
        BorrowMut::try_map(column, |column| {
            column
                .get_mut()
                .as_any_mut()
                .downcast_mut::<TypedColumn<T>>()
                .map(TypedColumn::as_mut_slice)
        })
        .ok()
    }

    #[inline]
    pub(crate) fn row_change(&self, component: ComponentTypeId, row: usize) -> Option<RowChange> {
        self.changes
            .get(&component)
            .map(|trackers| trackers.get(row))
    }

    #[inline]
    pub(crate) fn mark_changed(
        &self,
        component: ComponentTypeId,
        row: usize,
        cursor: ChangeCursor,
    ) {
        self.changes
            .get(&component)
            .expect("component change tracker must exist")
            .mark_changed(row, cursor);
    }

    /// Stamp a row through exclusive access. Returns false, without advancing
    /// the clock, when this table does not store the component.
    #[inline]
    pub(crate) fn mark_changed_exclusive(
        &mut self,
        component: ComponentTypeId,
        row: usize,
        clock: &mut ChangeClock,
    ) -> bool {
        let Some(trackers) = self.changes.get_mut(&component) else {
            return false;
        };
        trackers.mark_changed_exclusive(row, clock.next_exclusive());
        true
    }

    #[inline]
    pub(crate) fn change_trackers(
        &self,
        component: ComponentTypeId,
    ) -> Option<&ComponentChangeTrackers> {
        self.changes.get(&component)
    }

    #[cfg(test)]
    pub(crate) fn change_tracker_len(&self, component: ComponentTypeId) -> Option<usize> {
        self.changes
            .get(&component)
            .map(ComponentChangeTrackers::len)
    }

    /// Return the entity handle stored at `row`.
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    #[inline]
    pub(crate) fn entity_at(&self, row: usize) -> Entity {
        self.entities[row]
    }

    /// Return `true` if this archetype contains a column for `type_id`.
    #[inline]
    pub fn has_component(&self, type_id: ComponentTypeId) -> bool {
        self.columns.contains_key(&type_id)
    }

    /// Return `true` if this table stores entities whose own active state is
    /// false.
    #[inline]
    pub(crate) fn is_self_disabled(&self) -> bool {
        self.has_component(ComponentTypeId::of::<Disabled>())
    }

    /// Return `true` if the entity at `row` is active in the hierarchy.
    #[inline]
    pub(crate) fn row_active(&self, row: usize) -> bool {
        !self.is_self_disabled() && !self.activity.inactive(row)
    }

    pub(crate) fn component_is_enableable(&self, component: ComponentTypeId) -> bool {
        self.enableable.contains(&component)
    }

    /// Return whether `component` is enabled on `row`, or `None` when this
    /// table has no such column.
    #[inline]
    pub(crate) fn component_enabled(&self, component: ComponentTypeId, row: usize) -> Option<bool> {
        self.changes
            .get(&component)
            .map(|trackers| !trackers.activity().inactive(row))
    }

    /// Enable or disable `component` on `row`, stamping the flip with
    /// `cursor` when the row is active. The column must exist.
    pub(crate) fn set_component_enabled(
        &mut self,
        component: ComponentTypeId,
        row: usize,
        enabled: bool,
        cursor: ChangeCursor,
    ) {
        let row_active = self.row_active(row);
        let enableable = self.component_is_enableable(component);
        let activity = self
            .changes
            .get_mut(&component)
            .expect("component enable targets a column the table has")
            .activity_mut();
        activity.set_enabled(row, enabled, row_active, cursor, enableable);
    }

    /// Record that the row just became active or inactive, along with each of
    /// its enabled components.
    pub(crate) fn stamp_activity(&mut self, row: usize, active: bool, cursor: ChangeCursor) {
        self.activity.stamp(row, active, cursor);
        for trackers in self.changes.values_mut() {
            if !trackers.activity().inactive(row) {
                trackers.activity_mut().stamp(row, active, cursor);
            }
        }
    }

    #[inline]
    pub(crate) fn activity(&self) -> &ActivityBits {
        &self.activity
    }

    #[inline]
    pub(crate) fn activity_mut(&mut self) -> &mut ActivityBits {
        &mut self.activity
    }
}
