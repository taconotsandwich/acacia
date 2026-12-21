mod select_options {
    use super::*;
    use acacia_ui_mount::{presentation_selected_index, presentation_selected_key, set_presentation_binding, set_presentation_selected_index, set_presentation_selected_key, UIBindingValue, UISelectionKey};
    use acacia_ui_api::{UIBindingId, UICommandError};

    const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
select, button { width: 100px; height: 20px; }
select > menu:popover-open { display: flex; flex-direction: column; width: 100px; height: 60px; }
option { width: 100px; height: 20px; }
option:active { background-color: red; }
</style></head><body><select id="pick" acacia-bind-selected-key="pick"><option id="a" value="a">Alpha</option><option id="b" value="b" disabled>Beta</option><option id="c" value="c">Charlie</option></select><button id="after"></button></body></html>"#;

    fn selection(world: &World, canvas: acacia_core::Entity) -> acacia_ui_mount::MountedSelection {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        state.selection_at(world, state.find_authored_node(world, "pick").unwrap())
    }

    fn opened(world: &World, canvas: acacia_core::Entity) -> bool {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(world);
        state.popups.is_open(
            controls::select::popup(views.tree(state), state.find_authored_node(world, "pick").unwrap()).unwrap(),
        )
    }

    fn layout_popups(world: &mut World) {
        ui_popup_state_system(world);
        settle_documents(world);
        ui_popup_placement_system(world);
    }

    #[test]
    pub(super) fn select_arrows_skip_disabled_options_and_open_navigation_cancels_without_committing(
    ) {
        let (mut world, canvas) = navigation_world(PAGE);
        assert_eq!(
            selection(&world, canvas).keys,
            vec![UISelectionKey::Text("a".into())]
        );
        tab_key(&mut world);
        hold_keys(&mut world, &["ArrowDown"]);
        assert_eq!(selection(&world, canvas).index, Some(2));
        // The position and the keys each report their own change.
        assert_eq!(addressed_change(&world, UIPropertyId::SELECTED_INDEX).len(), 1);
        assert_eq!(addressed_change(&world, UIPropertyId::SELECTED_KEYS).len(), 1);
        {
            let stream = world.resource::<acacia_events::EngineEventQueue>();
            let changed = |subject: acacia_ui_api::UIPropertyId| {
                let (record, arena) = stream
                    .ui_actions_with_arena().into_iter()
                    .find(|(record, _)| {
                        matches!(record.event.changed(), Some(UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEYS))
                            && record.event.subject == subject.value()
                    })
                    .unwrap();
                let acacia_ui_api::UIActionPayloadData::Value(value) =
                    record.event.payload.data().unwrap()
                else {
                    panic!("selection payload")
                };
                (value.data().unwrap(), arena)
            };
            let (index, _) = changed(acacia_ui_api::UIPropertyId::SELECTED_INDEX);
            assert!(matches!(index, acacia_ui_api::UIValueData::Integer(2)));
            let (acacia_ui_api::UIValueData::CollectionKeys(keys), arena) =
                changed(acacia_ui_api::UIPropertyId::SELECTED_KEYS)
            else {
                panic!("selection keys")
            };
            use acacia_ui_api::AbiType;
            let start = keys.offset() as usize;
            let key = acacia_ui_api::UICollectionKey::abi_read(
                &arena[start..start + acacia_ui_api::UICollectionKey::ABI_SIZE as usize],
            )
            .unwrap();
            assert_eq!(
                &arena[key.text.offset as usize..(key.text.offset + key.text.byte_len) as usize],
                b"c"
            );
        }
        hold_keys(&mut world, &[]);
        tap_key(&mut world, &[], "Enter");
        assert!(opened(&world, canvas));
        layout_popups(&mut world);
        tap_key(&mut world, &[], "Home");
        assert_eq!(selection(&world, canvas).index, Some(2));
        tap_key(&mut world, &[], "Escape");
        assert!(!opened(&world, canvas));
        assert_eq!(selection(&world, canvas).index, Some(2));
        assert_eq!(
            focused(&world, canvas),
            Some(node_index(&world, canvas, "#pick"))
        );
        tap_key(&mut world, &[], "Enter");
        layout_popups(&mut world);
        tap_key(&mut world, &[], "Home");
        hold_keys(&mut world, &["Enter"]);
        assert_eq!(selection(&world, canvas).index, Some(0));
        assert!(!opened(&world, canvas));
        assert_eq!(addressed_change(&world, UIPropertyId::SELECTED_INDEX).len(), 1);
        assert_eq!(addressed_change(&world, UIPropertyId::SELECTED_KEYS).len(), 1);
    }

    #[test]
    fn select_pointer_uses_popup_hit_testing_and_keeps_focus_on_trigger() {
        let (mut world, canvas) = navigation_world(PAGE);
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0]);
        assert!(opened(&world, canvas));
        layout_popups(&mut world);
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 50.0]);
        assert_eq!(selection(&world, canvas).index, Some(0));
        assert!(opened(&world, canvas));
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 70.0]);
        assert_eq!(selection(&world, canvas).index, Some(2));
        assert!(!opened(&world, canvas));
        assert_eq!(
            focused(&world, canvas),
            Some(node_index(&world, canvas, "#pick"))
        );
    }

    #[test]
    fn select_typed_prefix_searches_option_labels_and_tab_dismisses() {
        let (mut world, canvas) = navigation_world(PAGE);
        tab_key(&mut world);
        type_text(&mut world, PRIMARY_WINDOW_ID, "c");
        assert_eq!(selection(&world, canvas).index, Some(2));
        tap_key(&mut world, &[], "Enter");
        layout_popups(&mut world);
        type_text(&mut world, PRIMARY_WINDOW_ID, "a");
        assert_eq!(selection(&world, canvas).index, Some(2));
        tap_key(&mut world, &[], "Tab");
        assert!(!opened(&world, canvas));
        assert_eq!(
            focused(&world, canvas),
            Some(node_index(&world, canvas, "#after"))
        );
    }

    #[test]
    pub(super) fn select_presentation_and_binding_writes_resolve_both_facets_and_refuse_unknown_keys(
    ) {
        let (mut world, canvas) = navigation_world(PAGE);
        with_canvas_mut(&mut world, canvas, |world, state| {
            let pick = state.element_handle(world, "pick").unwrap();
            assert_eq!(set_presentation_selected_index(world, state, pick, Some(2)), Ok(true));
            assert_eq!(
                presentation_selected_key(world, state, pick),
                Ok(Some(UISelectionKey::Text("c".into())))
            );
            assert_eq!(
                set_presentation_selected_key(world, state, pick, Some(UISelectionKey::Text("missing".into()))),
                Err(UICommandError::WrongValueKind)
            );
            assert_eq!(presentation_selected_index(world, state, pick), Ok(Some(2)));
            assert_eq!(
                set_presentation_binding(
                    world,
                    state,
                    UIBindingId::from_name("pick"),
                    UIBindingValue::CollectionKey(UISelectionKey::Text("a".into()))
                ),
                Ok(true)
            );
            assert_eq!(presentation_selected_index(world, state, pick), Ok(Some(0)));
            assert_eq!(
                set_presentation_binding(
                    world,
                    state,
                    UIBindingId::from_name("pick"),
                    UIBindingValue::CollectionKey(UISelectionKey::Text("missing".into()))
                ),
                Err(UICommandError::WrongValueKind)
            );
            assert_eq!(presentation_selected_index(world, state, pick), Ok(Some(0)));
        });
    }

    #[test]
    pub(super) fn multiple_select_toggles_independent_keys_and_exposes_option_semantics() {
        let html = PAGE
            .replace("<select id=", "<select multiple id=")
            .replace("acacia-bind-selected-key=", "acacia-bind-selected-keys=");
        let (mut world, canvas) = navigation_world(&html);
        assert!(selection(&world, canvas).keys.is_empty());
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0]);
        layout_popups(&mut world);
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 30.0]);
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 70.0]);
        assert_eq!(selection(&world, canvas).keys.len(), 2);
        assert!(opened(&world, canvas));
        ui_semantics_system(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let pick = state
            .semantics()
            .get(state.element_handle(&world, "pick").unwrap())
            .unwrap();
        assert_eq!(pick.role, acacia_ui_mount::UISemanticRole::ComboBox);
        assert_eq!(pick.state.expanded, Some(true));
        assert_eq!(
            pick.value,
            acacia_ui_mount::UISemanticValue::Text("Alpha, Charlie".into())
        );
        let option = state
            .semantics()
            .get(state.element_handle(&world, "c").unwrap())
            .unwrap();
        assert_eq!(option.role, acacia_ui_mount::UISemanticRole::Option);
        assert!(option.state.selected);
        assert!(option.actions.invoke);
    }

    #[test]
    pub(super) fn select_label_is_shaped_from_selection_and_trigger_toggles_its_existing_popup() {
        let (mut world, canvas) = navigation_world(PAGE);
        let select = node_index(&world, canvas, "#pick");
        {
            let store = world.resource::<UIDocumentStore>();
            assert_eq!(
                store
                    .get(canvas)
                    .unwrap()
                    .shaped_text_key(&world, select)
                    .unwrap()
                    .text,
                "Alpha"
            );
        }
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0]);
        layout_popups(&mut world);
        click_on(&mut world, PRIMARY_WINDOW_ID, [20.0, 10.0]);
        assert!(!opened(&world, canvas));
        with_canvas_mut(&mut world, canvas, |world, state| {
            let handle = state.element_handle(world, "pick").unwrap();
            set_presentation_selected_index(world, state, handle, Some(2)).unwrap();
        });
        settle_documents(&mut world);
        let store = world.resource::<UIDocumentStore>();
        assert_eq!(
            store
                .get(canvas)
                .unwrap()
                .shaped_text_key(&world, select)
                .unwrap()
                .text,
            "Charlie"
        );
    }

    #[test]
    fn multiple_select_keyboard_opens_and_toggles_without_losing_other_keys() {
        let html = PAGE
            .replace("<select id=", "<select multiple id=")
            .replace("acacia-bind-selected-key=", "acacia-bind-selected-keys=");
        let (mut world, canvas) = navigation_world(&html);
        tab_key(&mut world);
        tap_key(&mut world, &[], "ArrowDown");
        assert!(opened(&world, canvas));
        layout_popups(&mut world);
        tap_key(&mut world, &[], "Space");
        assert_eq!(
            selection(&world, canvas).keys,
            vec![UISelectionKey::Text("a".into())]
        );
        tap_key(&mut world, &[], "ArrowDown");
        tap_key(&mut world, &[], "Space");
        assert_eq!(selection(&world, canvas).keys.len(), 2);
        tap_key(&mut world, &[], "Escape");
        assert!(!opened(&world, canvas));
        assert_eq!(selection(&world, canvas).keys.len(), 2);
    }

    #[test]
    fn select_semantics_tracks_provisional_option_without_moving_focus() {
        let (mut world, canvas) = navigation_world(PAGE);
        tab_key(&mut world);
        tap_key(&mut world, &[], "Enter");
        layout_popups(&mut world);
        tap_key(&mut world, &[], "End");
        {
            let store = world.resource::<UIDocumentStore>();
            let state = store.get(canvas).unwrap();
            let pick = state.element_handle(&world, "pick").unwrap();
            let option = state.element_handle(&world, "c").unwrap();
            let semantics = state.derive_semantics(&world);
            assert_eq!(semantics.focus, Some(pick));
            assert_eq!(semantics.get(pick).unwrap().active_descendant, Some(option));
            assert!(!semantics.get(option).unwrap().state.selected);
        }
        tap_key(&mut world, &[], "Escape");
        layout_popups(&mut world);
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let semantics = state.derive_semantics(&world);
        assert_eq!(
            semantics
                .get(state.element_handle(&world, "pick").unwrap())
                .unwrap()
                .active_descendant,
            None
        );
    }
}

#[test]
fn select_label_centres_in_the_content_box() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; }
        #s { width:200px; height:60px; box-sizing:border-box;
            padding:4px 14px; border-width:2px; font-size:20px; line-height:24px; }
        </style><select id="s"><option value="a">Alpha</option></select>"#;
    let (mut world, entity) = input_canvas(html, 300, 100);
    let select = node_index(&world, entity, "#s");
    placeholder_frame(&mut world);
    assert_close(
        painted_line_top(&world, entity, select),
        18.0,
        "select label line top",
    );
}
