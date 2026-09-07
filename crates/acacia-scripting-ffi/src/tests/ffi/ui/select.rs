use super::*;

#[test]
fn ffi_select_index_uses_canonical_option_selection_and_rejects_missing_positions() {
    let mut world = setup();
    let _guard = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut world).unwrap();
    let canvas = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [6; 16];
    assert_eq!(
        unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas), &data) },
        StatusCode::Ok
    );
    let bytes = compiled_document(
        r#"<select id="pick"><option value="a">Alpha</option><option value="b">Beta</option></select>"#,
    );
    let document = acacia_ui::UIDocumentLoader
        .load(&bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
        .unwrap();
    let state =
        acacia_ui::systems::build_canvas_state_from_doc(&document, None, canvas_build_config());
    world
        .resource_mut::<acacia_ui::UiDocumentStore>()
        .insert(canvas, state);
    assert_eq!(
        unsafe {
            acacia_ui_presentation_set_selected_index(
                FfiEntity::from(canvas),
                b"pick".as_ptr(),
                4,
                1,
                1,
            )
        },
        StatusCode::Ok
    );
    {
        let store = world.resource::<acacia_ui::UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui::presentation_selected_key(state, state.element_handle("pick").unwrap()),
            Ok(Some(acacia_ui::UiSelectionKey::Text("b".into())))
        );
    }
    assert_ne!(
        unsafe {
            acacia_ui_presentation_set_selected_index(
                FfiEntity::from(canvas),
                b"pick".as_ptr(),
                4,
                1,
                99,
            )
        },
        StatusCode::Ok
    );
    let (mut present, mut index) = (0, -1);
    assert_eq!(
        unsafe {
            acacia_ui_presentation_get_selected_index(
                FfiEntity::from(canvas),
                b"pick".as_ptr(),
                4,
                &mut present,
                &mut index,
            )
        },
        StatusCode::Ok
    );
    assert_eq!((present, index), (1, 1));
    assert_eq!(
        unsafe {
            acacia_ui_presentation_set_selected_index(
                FfiEntity::from(canvas),
                b"pick".as_ptr(),
                4,
                0,
                0,
            )
        },
        StatusCode::Ok
    );
    let store = world.resource::<acacia_ui::UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui::presentation_selected_key(state, state.element_handle("pick").unwrap()),
        Ok(None)
    );
}
