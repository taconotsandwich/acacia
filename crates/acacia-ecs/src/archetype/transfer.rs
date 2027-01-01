use smallvec::SmallVec;

use super::table::TableColumn;
use super::*;
use crate::change_detection::ColumnRow;
use crate::owned_value::OwnedValue;

impl TableColumn {
    /// Take `row` out of a column the row's next table lacks, keeping a value
    /// that has drop glue in `removed`.
    fn remove_staged(&mut self, row: usize, removed: &mut SmallVec<[OwnedValue; 8]>) {
        if let Some(value) = self.cell.get_mut().swap_remove_staged(row) {
            removed.push(value);
        }
        self.changes.swap_remove(row);
    }
}

impl Archetypes {
    /// Move one row into another archetype.
    ///
    /// Returns the new row and the entity swapped into the vacated source row.
    ///
    pub(crate) fn transfer_row(
        &mut self,
        source: (ArchetypeId, usize),
        target: ArchetypeId,
        entity: Entity,
        added_components: &mut [&mut dyn crate::column::ComponentSource],
        added_cursor: Option<ChangeCursor>,
        removed: &mut SmallVec<[OwnedValue; 8]>,
    ) -> (usize, Option<Entity>) {
        let (source, source_row) = source;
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
        let added_types: SmallVec<[ComponentTypeId; 16]> =
            added_components.iter().map(|source| source.type_id()).collect();

        let new_row = target_table.entities.len();
        let source_row_active = source_table.row_active(source_row);
        target_table.entities.push(entity);
        target_table.activity.push(
            source_table.activity.inactive(source_row),
            source_table.activity.activation(source_row),
        );

        // Both tables hold their columns in ascending id order, so one walk
        // pairs the columns they share and finds the ones the target lacks.
        let mut source_columns = source_table
            .component_types
            .iter()
            .zip(&mut source_table.columns)
            .peekable();
        for (&type_id, destination) in target_table.component_types.iter().zip(&mut target_table.columns) {
            while let Some((_, dropped)) = source_columns.next_if(|(source_type, _)| **source_type < type_id) {
                dropped.remove_staged(source_row, removed);
            }
            let retained = source_columns.next_if(|(source_type, _)| **source_type == type_id);
            let added = added_types.iter().position(|added_type| *added_type == type_id);
            let column_row = if let Some(index) = added {
                debug_assert!(
                    retained.is_none(),
                    "an added component is not one the source table holds"
                );
                added_components[index].push_into(destination.cell.get_mut());
                let added = added_cursor.expect("new components require an addition cursor");
                ColumnRow {
                    change: RowChange {
                        added,
                        changed: ChangeCursor::START,
                    },
                    disabled: false,
                    activation: RowActivation::default(),
                    // It starts enabled, whatever the one it may replace was.
                    inactive_flip: if source_row_active { ChangeCursor::START } else { added },
                }
            } else {
                let (_, source) = retained.expect("retained component must exist in source archetype");
                let column_row = source.changes.column_row(source_row);
                source.cell.get_mut().move_to(source_row, destination.cell.get_mut());
                source.changes.swap_remove(source_row);
                column_row
            };
            destination.changes.push_moved(column_row);
        }
        for (_, dropped) in source_columns {
            dropped.remove_staged(source_row, removed);
        }

        let last = source_table
            .entities
            .len()
            .checked_sub(1)
            .expect("source table is empty");
        source_table.entities.swap(source_row, last);
        source_table.entities.pop();
        source_table.activity.swap_remove(source_row);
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
