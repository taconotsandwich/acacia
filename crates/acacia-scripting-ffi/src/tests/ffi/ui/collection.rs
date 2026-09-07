use super::*;

fn mount_collection(world: &mut World) -> acacia_core::Entity {
    let canvas = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [5; 16];
    assert_eq!(
        unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas), &data) },
        StatusCode::Ok
    );
    let bytes = compiled_document(
        r#"<html><head><ui-template name="row"><label id="label" data-item-key="$key" data-bind-text="$item.label"></label></ui-template></head><body><div id="list" data-items="rows" data-item-template="row"></div></body></html>"#,
    );
    let document = acacia_ui::UIDocumentLoader
        .load(&bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
        .unwrap();
    let state =
        acacia_ui::systems::build_canvas_state_from_doc(&document, None, canvas_build_config());
    world
        .resource_mut::<acacia_ui::UiDocumentStore>()
        .insert(canvas, state);
    canvas
}

fn key(integer: i64) -> FfiUiCollectionKey {
    FfiUiCollectionKey {
        kind: 1,
        integer,
        text_ptr: std::ptr::null(),
        text_len: 0,
    }
}

fn field(record: i32, text: &[u8]) -> FfiUiCollectionField {
    FfiUiCollectionField {
        record,
        name_ptr: b"label".as_ptr(),
        name_len: 5,
        kind: 4,
        boolean: 0,
        integer: 0,
        number: 0.0,
        text_ptr: text.as_ptr(),
        text_len: text.len() as i32,
        asset: [0; 16],
    }
}

fn replace(
    canvas: acacia_core::Entity,
    keys: &[FfiUiCollectionKey],
    fields: &[FfiUiCollectionField],
) -> StatusCode {
    unsafe {
        acacia_ui_collection_replace(
            FfiEntity::from(canvas),
            b"rows".as_ptr(),
            4,
            keys.as_ptr(),
            keys.len() as i32,
            fields.as_ptr(),
            fields.len() as i32,
        )
    }
}

#[test]
fn ffi_collection_records_reach_the_same_keyed_projection_as_rust() {
    let mut world = setup();
    let _guard = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut world).unwrap();
    let canvas = mount_collection(&mut world);
    assert_eq!(
        replace(
            canvas,
            &[key(1), key(2)],
            &[field(0, b"first"), field(1, b"second")]
        ),
        StatusCode::Ok
    );
    let mut count = 0;
    assert_eq!(
        unsafe {
            acacia_ui_collection_count(FfiEntity::from(canvas), b"rows".as_ptr(), 4, &mut count)
        },
        StatusCode::Ok
    );
    assert_eq!(count, 2);
    let before = {
        let store = world.resource::<acacia_ui::UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let handle = state
            .collection_item_handle(
                state.element_handle("list").unwrap(),
                &acacia_ui::UiSelectionKey::Integer(1),
                "label",
            )
            .unwrap();
        assert_eq!(state.read_text(handle), Ok(Some("first".into())));
        handle
    };
    let change = FfiUiCollectionChange {
        kind: 2,
        key: key(1),
        after: key(2),
    };
    assert_eq!(
        unsafe {
            acacia_ui_collection_apply(
                FfiEntity::from(canvas),
                b"rows".as_ptr(),
                4,
                &change,
                1,
                std::ptr::null(),
                0,
            )
        },
        StatusCode::Ok
    );
    let store = world.resource::<acacia_ui::UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.read_text(before), Ok(Some("first".into())));
    let records =
        acacia_ui::presentation_collection(state, acacia_ui::UiCollectionId::from_name("rows"))
            .unwrap();
    assert_eq!(
        records.iter().map(|record| &record.key).collect::<Vec<_>>(),
        [
            &acacia_ui::UiSelectionKey::Integer(2),
            &acacia_ui::UiSelectionKey::Integer(1)
        ]
    );
}

#[test]
fn ffi_collection_rejects_duplicate_fields_and_invalid_arrays_atomically() {
    let mut world = setup();
    let _guard = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut world).unwrap();
    let canvas = mount_collection(&mut world);
    assert_eq!(
        replace(canvas, &[key(1)], &[field(0, b"kept")]),
        StatusCode::Ok
    );
    assert_eq!(
        replace(canvas, &[key(2)], &[field(0, b"a"), field(0, b"b")]),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        replace(canvas, &[key(2)], &[field(1, b"absent owner")]),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_ui_collection_replace(
                FfiEntity::from(canvas),
                b"rows".as_ptr(),
                4,
                std::ptr::null(),
                1,
                std::ptr::null(),
                0,
            )
        },
        StatusCode::InvalidArgument
    );
    let store = world.resource::<acacia_ui::UiDocumentStore>();
    let records = acacia_ui::presentation_collection(
        store.get(canvas).unwrap(),
        acacia_ui::UiCollectionId::from_name("rows"),
    )
    .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].key, acacia_ui::UiSelectionKey::Integer(1));
    assert_eq!(
        records[0].field(acacia_ui::UiCollectionFieldId::from_name("label")),
        Some(&acacia_ui::UiBindingValue::Text("kept".into()))
    );
}
