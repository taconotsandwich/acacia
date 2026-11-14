use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::{
    MountedUiInstance, UiBindingValue, UiCollectionRecord, UiSelectionKey, UiSemanticRole,
};
use acacia_ui_api::{UiCollectionFieldId, UiCollectionId};

const MARKUP: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
table-view { width: 300px; height: 124px; }
table-header { height: 24px; }
</style><ui-template name="row"><table-row id="row" data-item-key="$key">
<table-cell id="label" name="label" data-bind-text="$item.label"></table-cell>
<table-cell id="status" name="status" data-bind-text="$item.status"></table-cell>
</table-row></ui-template></head><body><table-view id="table" selection-mode="single" data-items="rows" data-item-template="row" item-height="20" overscan="1">
<table-column id="label-header" name="label" field="label" column-width="120" sortable>Label</table-column>
<table-column id="status-header" name="status" field="status" column-width="1fr">Status</table-column>
</table-view></body></html>"#;

fn key(value: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(value)
}
fn record(value: i64, label: &str) -> UiCollectionRecord {
    UiCollectionRecord::new(
        key(value),
        vec![
            (
                UiCollectionFieldId::from_name("label"),
                UiBindingValue::Text(label.to_owned()),
            ),
            (
                UiCollectionFieldId::from_name("status"),
                UiBindingValue::Text("Ready".to_owned()),
            ),
        ],
    )
}
fn fill(state: &mut MountedUiInstance, records: Vec<UiCollectionRecord>) {
    crate::replace_presentation_collection(state, UiCollectionId::from_name("rows"), records)
        .unwrap();
}
fn projected(state: &MountedUiInstance) -> Vec<UiSelectionKey> {
    state
        .collections
        .projection(0)
        .unwrap()
        .mounted
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}

#[test]
pub(super) fn table_virtual_rows_use_the_header_origin_and_shared_column_widths() {
    let (mut world, entity) = input_canvas(MARKUP, 400, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        (0..1000)
            .map(|index| record(index, &index.to_string()))
            .collect(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let stale;
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let table = state.element_handle("table").unwrap();
        let row = state.collection_item_handle(table, &key(0), "row").unwrap();
        let label = state
            .collection_item_handle(table, &key(0), "label")
            .unwrap();
        let status = state
            .collection_item_handle(table, &key(0), "status")
            .unwrap();
        stale = row;
        let rect = |handle| state.layout_rect(state.resolve(handle).unwrap()).unwrap();
        assert_eq!(rect(row).y, 24.0);
        assert_eq!(rect(label).width, 120.0);
        assert_eq!(rect(status).width, 180.0);
        assert_eq!(
            rect(status).x,
            rect(state.element_handle("status-header").unwrap()).x
        );
        assert_eq!(
            state.collections.projection(0).unwrap().rows.total(),
            20_024.0
        );
        assert!(state.collections.projection(0).unwrap().items.len() <= 8);
        let semantics = state.derive_semantics();
        assert_eq!(semantics.get(table).unwrap().role, UiSemanticRole::Table);
        assert_eq!(
            semantics.get(table).unwrap().table.unwrap().row_count,
            Some(1001)
        );
        assert_eq!(semantics.get(status).unwrap().role, UiSemanticRole::Cell);
        assert_eq!(
            semantics.get(status).unwrap().table.unwrap().column_index,
            Some(1)
        );
        assert_eq!(semantics.get(status).unwrap().parent, Some(row));
        crate::systems::scroll::scroll_to(state, state.resolve(table).unwrap(), [0.0, 2024.0])
            .unwrap();
    }
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(state.resolve(stale), Err(crate::UiHandleRefusal::Stale));
    let row = state
        .collection_item_handle(state.element_handle("table").unwrap(), &key(100), "row")
        .unwrap();
    assert_eq!(
        state.layout_rect(state.resolve(row).unwrap()).unwrap().y,
        0.0
    );
    assert_eq!(
        state
            .derive_semantics()
            .get(row)
            .unwrap()
            .table
            .unwrap()
            .row_index,
        Some(101)
    );
    assert!(state.collections.projection(0).unwrap().items.len() <= 9);
}

#[test]
fn table_fractional_columns_resize_with_the_viewport() {
    let (mut world, entity) = input_canvas(MARKUP, 500, 300);
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        vec![record(1, "Label")],
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let table = state
            .resolve(state.element_handle("table").unwrap())
            .unwrap();
        super::set_inline_style_property(state, table, "width", &super::px_value(400.0));
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let table = state.element_handle("table").unwrap();
    let cell = state
        .collection_item_handle(table, &key(1), "status")
        .unwrap();
    let header = state.element_handle("status-header").unwrap();
    assert_eq!(
        state
            .layout_rect(state.resolve(cell).unwrap())
            .unwrap()
            .width,
        280.0
    );
    assert_eq!(
        state
            .layout_rect(state.resolve(header).unwrap())
            .unwrap()
            .width,
        280.0
    );
}

#[test]
pub(super) fn table_pointer_and_keyboard_sort_preserve_keys_and_source_records() {
    let (mut world, entity) = input_canvas(MARKUP, 400, 300);
    let source = vec![record(1, "Beta"), record(2, "Alpha"), record(3, "Alpha")];
    fill(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        source.clone(),
    );
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        crate::set_presentation_selected_key(
            state,
            state.element_handle("table").unwrap(),
            Some(key(1)),
        )
        .unwrap();
    }
    super::click_at(&mut world, [8.0, 10.0]);
    ui_layout_system(&mut world);
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        assert_eq!(projected(state), vec![key(2), key(3), key(1)]);
        assert_eq!(
            crate::presentation_selected_index(state, state.element_handle("table").unwrap()),
            Ok(Some(2))
        );
        let header = state.element_handle("label-header").unwrap();
        assert_eq!(
            state
                .derive_semantics()
                .get(header)
                .unwrap()
                .table
                .unwrap()
                .sort_ascending,
            Some(true)
        );
        state.focused_node = Some(state.resolve(header).unwrap());
    }
    super::tap_key(&mut world, &[], "Enter");
    ui_layout_system(&mut world);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    assert_eq!(projected(state), vec![key(1), key(2), key(3)]);
    assert_eq!(
        crate::presentation_selected_index(state, state.element_handle("table").unwrap()),
        Ok(Some(0))
    );
    assert_eq!(
        crate::presentation_collection(state, UiCollectionId::from_name("rows")),
        Ok(source)
    );
    let stream = world.resource::<crate::UiActionStream>();
    assert!(
        stream
            .iter_with_arena()
            .any(|(record, _)| record.event.changed() == Some(acacia_ui_api::UiPropertyId::VALUE))
    );
}
