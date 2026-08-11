use smallvec::SmallVec;

use super::*;

impl Archetypes {
    /// Move one row into another archetype.
    ///
    /// Returns the new row and the entity swapped into the vacated source row.
    ///
    /// # Safety
    ///
    /// `source_row` must identify a live source row. Every added pointer must
    /// reference an initialized value of the registered `Send + Sync + 'static`
    /// representation compatible with its destination column and remain valid
    /// for the duration of this call. For non-`Copy` added values, ownership
    /// transfers into the target row; sources must not be accessed or dropped
    /// afterward and must not alias another owned value or relocated storage.
    pub(crate) unsafe fn transfer_row(
        &mut self,
        source: ArchetypeId,
        source_row: usize,
        target: ArchetypeId,
        entity: Entity,
        added_components: &[(ComponentTypeId, *const u8)],
        added_cursor: Option<ChangeCursor>,
    ) -> (usize, Option<Entity>) {
        assert_ne!(source, target, "structural move must change archetype");

        let source_index = source.0 as usize;
        let target_index = target.0 as usize;
        let (source_table, target_table) = if source_index < target_index {
            let (before_target, target_and_after) = self.tables.split_at_mut(target_index);
            (&mut before_target[source_index], &mut target_and_after[0])
        } else {
            let (before_source, source_and_after) = self.tables.split_at_mut(source_index);
            (&mut source_and_after[0], &mut before_source[target_index])
        };
        let target_was_empty = target_table.is_empty();

        let target_types: SmallVec<[ComponentTypeId; 16]> =
            target_table.component_types.iter().copied().collect();
        for &type_id in &target_types {
            if added_components
                .iter()
                .any(|(added_type, _)| *added_type == type_id)
            {
                continue;
            }
            let source = source_table
                .columns
                .get(&type_id)
                .expect("retained component must exist in source archetype")
                .get();
            let destination = target_table
                .columns
                .get(&type_id)
                .expect("retained component must exist in target archetype")
                .get();
            assert_eq!(
                source.as_any().type_id(),
                destination.as_any().type_id(),
                "matching component id resolved to different column implementations"
            );
        }

        let new_row = target_table.entities.len();
        target_table.entities.push(entity);

        for type_id in target_types {
            let change = if let Some((_, data)) = added_components
                .iter()
                .find(|(added_type, _)| *added_type == type_id)
            {
                let destination = target_table
                    .columns
                    .get_mut(&type_id)
                    .expect("added component must exist in target archetype")
                    .get_mut();
                // SAFETY: the caller provides the representation and ownership
                // contract for newly added values.
                unsafe { destination.push(*data) };
                RowChange {
                    added: added_cursor.expect("new components require an addition cursor"),
                    changed: ChangeCursor::START,
                }
            } else {
                let change = source_table
                    .row_change(type_id, source_row)
                    .expect("retained component must have change state");
                let source = source_table
                    .columns
                    .get_mut(&type_id)
                    .expect("retained component must exist in source archetype")
                    .get_mut();
                let destination = target_table
                    .columns
                    .get_mut(&type_id)
                    .expect("retained component must exist in target archetype")
                    .get_mut();
                source.move_to(source_row, destination);
                change
            };
            target_table
                .changes
                .get_mut(&type_id)
                .expect("target component must have change state")
                .push(change);
        }

        for (&type_id, column) in &mut source_table.columns {
            if !target_table.columns.contains_key(&type_id) {
                column.get_mut().swap_remove_forget(source_row);
            }
        }

        let last = source_table
            .entities
            .len()
            .checked_sub(1)
            .expect("source table is empty");
        source_table.entities.swap(source_row, last);
        source_table.entities.pop();
        for trackers in source_table.changes.values_mut() {
            trackers.swap_remove(source_row);
        }
        let swapped = if source_row == last {
            None
        } else {
            Some(source_table.entities[source_row])
        };
        let source_became_empty = source_table.is_empty();
        if target_was_empty {
            self.activate(target);
        }
        if source_became_empty {
            self.deactivate(source);
        }
        (new_row, swapped)
    }
}
