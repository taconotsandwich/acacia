use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{MountedUIInstance, UIBindingValue, UICollectionRecord, UISelectionKey, UISemanticRole};
use acacia_ui_api::{UICollectionFieldId, UICollectionId};

pub const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { width: 300px; height: 124px; }
table.wide { width: 400px; }
thead { height: 24px; }
</style><template name="row"><tr id="row" acacia-item-key="$key" style="height: 20px">
<td id="label" acacia-bind-text="$item.label"></td>
<td id="status" acacia-bind-text="$item.status"></td>
</tr></template></head><body><table id="table" aria-multiselectable="false" acacia-items="rows" acacia-item-template="row" acacia-overscan="1">
<thead><tr>
<th id="label-header" acacia-field="label" acacia-sortable style="width: 120px">Label</th>
<th id="status-header" acacia-field="status">Status</th>
</tr></thead>
</table></body></html>"#;

pub fn key(value: i64) -> UISelectionKey {
    UISelectionKey::Integer(value)
}
pub fn record(value: i64, label: &str) -> UICollectionRecord {
    UICollectionRecord::new(
        key(value),
        vec![
            (
                UICollectionFieldId::from_name("label"),
                UIBindingValue::text(label.to_owned()),
            ),
            (
                UICollectionFieldId::from_name("status"),
                UIBindingValue::text("Ready".to_owned()),
            ),
        ],
    )
}
pub fn fill(world: &mut acacia_ecs::World, state: &mut MountedUIInstance, records: Vec<UICollectionRecord>) {
    crate::replace_presentation_collection(world, state, UICollectionId::from_name("rows"), records).unwrap();
}
pub fn table_virtual_rows_use_the_header_origin_and_shared_column_widths() {
    let (mut world, entity) = input_canvas(MARKUP, 400, 300);
    super::with_canvas_mut(&mut world, entity, |world, state| {
        fill(
            world,
            state,
            (0..1000).map(|index| record(index, &index.to_string())).collect(),
        );
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let stale = super::with_canvas_mut(&mut world, entity, |world, state| {
        let table = state.element_handle(world, "table").unwrap();
        let row = state.collection_item_handle(world, table, &key(0), "row").unwrap();
        let label = state.collection_item_handle(world, table, &key(0), "label").unwrap();
        let status = state.collection_item_handle(world, table, &key(0), "status").unwrap();
        let rect = |handle| state.layout_rect(world, state.resolve(world, handle).unwrap()).unwrap();
        assert_eq!(rect(row).y(), 24.0);
        assert_eq!(rect(label).width(), 120.0);
        assert_eq!(rect(status).width(), 180.0);
        assert_eq!(
            rect(status).x(),
            rect(state.element_handle(world, "status-header").unwrap()).x()
        );
        assert_eq!(state.collections.projection(0).unwrap().rows.total(), 20_024.0);
        assert!(state.collections.projection(0).unwrap().mounted.len() <= 8);
        let semantics = state.derive_semantics(world);
        assert_eq!(semantics.get(table).unwrap().role, UISemanticRole::Table);
        assert_eq!(semantics.get(table).unwrap().table.unwrap().row_count, Some(1001));
        assert_eq!(semantics.get(status).unwrap().role, UISemanticRole::Cell);
        assert_eq!(semantics.get(status).unwrap().table.unwrap().column_index, Some(1));
        assert_eq!(semantics.get(status).unwrap().parent, Some(row));
        let table_entity = state.resolve(world, table).unwrap();
        crate::systems::scroll::scroll_to(world, state, table_entity, [0.0, 2024.0]).unwrap();
        row
    });
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.resolve(&world, stale), Err(crate::UIHandleRefusal::Stale));
    let table_handle = state.element_handle(&world, "table").unwrap();
    let row = state
        .collection_item_handle(&world, table_handle, &key(100), "row")
        .unwrap();
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, row).unwrap())
            .unwrap()
            .y(),
        0.0
    );
    assert_eq!(
        state
            .derive_semantics(&world)
            .get(row)
            .unwrap()
            .table
            .unwrap()
            .row_index,
        Some(101)
    );
    assert!(state.collections.projection(0).unwrap().mounted.len() <= 9);
}
