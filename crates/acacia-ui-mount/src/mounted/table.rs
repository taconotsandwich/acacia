use std::cmp::Ordering;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICollectionFieldId;

use super::{MountedUIInstance, UICollectionRecord};
use crate::components::{UIElement, UILayoutState};
use crate::ecs_dom::ui_parent;
use crate::presentation::UIBindingValue;

pub fn order(records: &[UICollectionRecord], sort: Option<(UICollectionFieldId, bool)>) -> Vec<(usize, u32)> {
    let mut indices: Vec<_> = (0..records.len()).map(|index| (index, 0)).collect();
    if let Some((field, ascending)) = sort {
        indices.sort_by(|&(left, _), &(right, _)| {
            let ordering = compare(records[left].field(field), records[right].field(field));
            if ascending { ordering } else { ordering.reverse() }
        });
    }
    indices
}

fn compare(left: Option<&UIBindingValue>, right: Option<&UIBindingValue>) -> Ordering {
    use acacia_value::Value;
    match (left, right) {
        (Some(UIBindingValue::Value(Value::String(left))), Some(UIBindingValue::Value(Value::String(right)))) => {
            left.cmp(right)
        }
        (Some(UIBindingValue::Value(Value::Float(left))), Some(UIBindingValue::Value(Value::Float(right)))) => {
            left.total_cmp(right)
        }
        (Some(UIBindingValue::Value(Value::Int(left))), Some(UIBindingValue::Value(Value::Int(right)))) => {
            left.cmp(right)
        }
        (Some(UIBindingValue::Value(Value::Bool(left))), Some(UIBindingValue::Value(Value::Bool(right)))) => {
            left.cmp(right)
        }
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

impl MountedUIInstance {
    pub fn table_column(&self, world: &World, mut target: Entity) -> Option<(usize, usize)> {
        loop {
            for (table, definition) in self.tables.iter().enumerate() {
                if let Some(column) = definition.columns.iter().position(|column| column.header == target) {
                    return Some((table, column));
                }
            }
            target = ui_parent(world, self.root, target)?;
        }
    }

    pub fn sort_table_column(&mut self, world: &mut World, target: Entity) -> Option<(Entity, bool)> {
        let (table_idx, col_idx) = self.table_column(world, target)?;
        let (table_view, header, field, columns): (
            Entity,
            Entity,
            UICollectionFieldId,
            Vec<(Entity, UICollectionFieldId)>,
        ) = {
            let table = &self.tables[table_idx];
            let column = &table.columns[col_idx];
            if !column.sortable {
                return None;
            }
            (
                table.view,
                column.header,
                column.field,
                table.columns.iter().map(|c| (c.header, c.field)).collect(),
            )
        };
        let view = self
            .collection_views
            .iter()
            .position(|view| view.element == table_view)?;
        let collection = self.collection_views[view].collection;
        let projection = self.collections.projection_mut(view)?;
        let ascending = projection.sort != Some((field, true));
        projection.sort = Some((field, ascending));
        for (col_header, col_field) in columns {
            if let Some(mut el) = world.get_component_mut::<UIElement>(col_header) {
                el.table_sort = (col_field == field).then_some(ascending);
            }
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(col_header) {
                layout.mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
            }
        }
        self.project_collection(world, collection);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(header) {
            layout.mark(acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
        Some((header, ascending))
    }
}
