use smallvec::SmallVec;

use super::*;
use crate::change_detection::ColumnRow;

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
        removed: &mut SmallVec<[crate::owned_value::OwnedValue; 8]>,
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

        let target_types: SmallVec<[ComponentTypeId; 16]> = target_table.component_types.iter().copied().collect();
        for &type_id in &target_types {
            if added_types.contains(&type_id) {
                continue;
            }
            let source_type = source_table
                .columns
                .get_mut(&type_id)
                .expect("retained component must exist in source archetype")
                .get_mut()
                .as_any()
                .type_id();
            let destination_type = target_table
                .columns
                .get_mut(&type_id)
                .expect("retained component must exist in target archetype")
                .get_mut()
                .as_any()
                .type_id();
            assert_eq!(
                source_type, destination_type,
                "matching component id resolved to different column implementations"
            );
        }

        let new_row = target_table.entities.len();
        target_table.entities.push(entity);
        target_table.activity.push(
            source_table.activity.inactive(source_row),
            source_table.activity.activation(source_row),
        );

        for type_id in target_types {
            let column_row = if let Some(source) = added_types
                .iter()
                .position(|added_type| *added_type == type_id)
                .map(|index| &mut added_components[index])
            {
                let destination = target_table
                    .columns
                    .get_mut(&type_id)
                    .expect("added component must exist in target archetype");
                source.push_into(destination.get_mut());
                let added = added_cursor.expect("new components require an addition cursor");
                ColumnRow {
                    change: RowChange {
                        added,
                        changed: ChangeCursor::START,
                    },
                    disabled: false,
                    activation: RowActivation::default(),
                    // It starts enabled, whatever the one it may replace was.
                    inactive_flip: if !source_table.row_active(source_row) {
                        added
                    } else {
                        ChangeCursor::START
                    },
                }
            } else {
                let column_row = source_table
                    .change_trackers(type_id)
                    .expect("retained component must have change state")
                    .column_row(source_row);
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
                column_row
            };
            target_table
                .changes
                .get_mut(&type_id)
                .expect("target component must have change state")
                .push_moved(column_row);
        }

        for (&type_id, column) in &mut source_table.columns {
            if !target_table.columns.contains_key(&type_id)
                && let Some(value) = column.get_mut().swap_remove_staged(source_row)
            {
                removed.push(value);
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
