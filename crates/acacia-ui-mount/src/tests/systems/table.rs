use super::{UiDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
#[test]
pub(in crate::systems) fn table_virtual_rows_use_the_header_origin_and_shared_column_widths() {
    crate::test_support::systems::table::table_virtual_rows_use_the_header_origin_and_shared_column_widths();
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

use crate::test_support::systems::table::{MARKUP, fill, key, record};
