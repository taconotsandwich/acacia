use smallvec::SmallVec;

use super::*;

impl Archetypes {
    /// Copy one row into another archetype and forget the source ownership.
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

        let mut component_data: SmallVec<[(ComponentTypeId, *const u8); 16]> =
            SmallVec::with_capacity(target_table.component_types().len());
        let mut change_data: SmallVec<[(ComponentTypeId, RowChange); 16]> =
            SmallVec::with_capacity(target_table.component_types().len());
        for &type_id in target_table.component_types() {
            if let Some((_, data)) = added_components
                .iter()
                .find(|(added_type, _)| *added_type == type_id)
            {
                component_data.push((type_id, *data));
                change_data.push((
                    type_id,
                    RowChange {
                        added: added_cursor.expect("new components require an addition cursor"),
                        changed: ChangeCursor::START,
                    },
                ));
                continue;
            }

            let column = source_table
                .get_column(type_id)
                .expect("retained component must exist in source archetype");
            component_data.push((type_id, column.get(source_row)));
            change_data.push((
                type_id,
                source_table
                    .row_change(type_id, source_row)
                    .expect("retained component must have change state"),
            ));
        }

        // SAFETY: Retained values move from the source row, which is forgotten
        // below, and the caller supplies the representation and ownership
        // guarantees for added values.
        let new_row = unsafe { target_table.push_row(entity, &component_data, &change_data) };
        let swapped = source_table.swap_remove_row_forget(source_row);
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
