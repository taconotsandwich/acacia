use std::cmp::Ordering;

use super::{MountedUiInstance, UiCollectionRecord};
use crate::presentation::UiBindingValue;
use acacia_ui_api::UiCollectionFieldId;

pub(crate) fn order(
    records: &[UiCollectionRecord],
    sort: Option<(UiCollectionFieldId, bool)>,
) -> Vec<(usize, u32)> {
    let mut indices: Vec<_> = (0..records.len()).map(|index| (index, 0)).collect();
    if let Some((field, ascending)) = sort {
        indices.sort_by(|&(left, _), &(right, _)| {
            let ordering = compare(records[left].field(field), records[right].field(field));
            if ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });
    }
    indices
}

fn compare(left: Option<&UiBindingValue>, right: Option<&UiBindingValue>) -> Ordering {
    match (left, right) {
        (Some(UiBindingValue::Text(left)), Some(UiBindingValue::Text(right))) => left.cmp(right),
        (Some(UiBindingValue::Number(left)), Some(UiBindingValue::Number(right))) => {
            left.total_cmp(right)
        }
        (Some(UiBindingValue::Integer(left)), Some(UiBindingValue::Integer(right))) => {
            left.cmp(right)
        }
        (Some(UiBindingValue::Boolean(left)), Some(UiBindingValue::Boolean(right))) => {
            left.cmp(right)
        }
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

impl MountedUiInstance {
    pub(crate) fn table_column(&self, mut target: u32) -> Option<(usize, usize)> {
        loop {
            for (table, definition) in self.document.tables.iter().enumerate() {
                if let Some(column) = definition
                    .columns
                    .iter()
                    .position(|column| column.header == target)
                {
                    return Some((table, column));
                }
            }
            target = self.view().parent(target)?;
        }
    }

    pub(crate) fn sort_table_column(&mut self, target: u32) -> Option<(u32, bool)> {
        let (table, column) = self.table_column(target)?;
        let table = &self.document.tables[table];
        let column = &table.columns[column];
        if !column.sortable {
            return None;
        }
        let (header, field) = (column.header, column.field);
        let view = self
            .document
            .collection_views
            .iter()
            .position(|view| view.element == table.view)?;
        let collection = self.document.collection_views[view].collection;
        let projection = self.collections.projection_mut(view)?;
        let ascending = projection.sort != Some((field, true));
        projection.sort = Some((field, ascending));
        for column in &table.columns {
            let node = &mut self.nodes[column.header as usize];
            node.table_sort = (column.field == field).then_some(ascending);
            node.mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
        self.project_collection(collection);
        self.nodes[header as usize].mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        Some((header, ascending))
    }
}
