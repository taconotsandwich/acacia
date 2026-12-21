#[test]
fn script_select_writes_and_reads_the_same_canonical_option_record() {
    let (mut world, canvas) = world(
        r#"<select id="pick"><option value="alpha">Alpha</option><option value="beta">Beta</option></select>"#,
    );

    let pick_entity = {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element_by_id("pick").unwrap();
        assert_eq!(pick.set_selected_index(Some(1)), Ok(true));
        assert_eq!(pick.selected_key(), Some(UICollectionKey::Text("beta".into())));
        assert_eq!(pick.set_selected_index(Some(10)), Err(UICommandError::WrongValueKind));
        assert_eq!(pick.show_popover(), Ok(true));
        pick.entity()
    };
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element(pick_entity)
            .unwrap()
            .selected_key(),
        Some(UICollectionKey::Text("beta".into()))
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    assert!(state.popups.is_open(
        acacia_ui_mount::systems::controls::select::popup(
            views.tree(state),
            state.resolve(&world, pick_entity).unwrap()
        )
        .unwrap()
    ));
}

#[test]
fn collection_options_preserve_key_selection_and_handles_through_script_reorder() {
    let html = r#"<!DOCTYPE html><html><head><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head><body><select id="pick" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let (mut world, canvas) = world(html);
    let collection = UICollectionId::from_name("choices");

    let (pick_entity, handle) = {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element_by_id("pick").unwrap();
        doc.replace_collection(
            collection,
            &[collection_record(1, "first"), collection_record(2, "second")],
        )
        .unwrap();
        pick.set_selected_key(Some(&UICollectionKey::Integer(2))).unwrap();
        let handle = doc
            .find_collection_item(&pick, &UICollectionKey::Integer(2), "option")
            .unwrap()
            .entity();
        (pick.entity(), handle)
    };
    frame(&mut world);

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(2, "second renamed"), collection_record(1, "first")],
        )
        .unwrap();
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element(pick_entity).unwrap();
        assert_eq!(
            doc.find_collection_item(&pick, &UICollectionKey::Integer(2), "option")
                .map(|el| el.entity()),
            Some(handle)
        );
        assert_eq!(pick.selected_index(), Some(0));
    }
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let views = UIWorldViews::new(&world);
        let view = views.tree(state);
        assert!(view.is_selected(state.resolve(&world, handle).unwrap()));
        assert_eq!(
            acacia_ui_mount::systems::controls::select::display(view, state.resolve(&world, pick_entity).unwrap()),
            "second renamed"
        );
    }

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[collection_record(1, "first")])
        .unwrap();
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element(pick_entity).unwrap();
        assert_eq!(pick.selected_key(), Some(UICollectionKey::Integer(1)));
        assert_eq!(pick.selected_index(), Some(0));
        assert!(doc.get_element(handle).is_none());
    }
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let views = UIWorldViews::new(&world);
        assert_eq!(
            acacia_ui_mount::systems::controls::select::display(
                views.tree(state),
                state.resolve(&world, pick_entity).unwrap()
            ),
            "first"
        );
        assert!(state.resolve(&world, handle).is_err());
    }

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[])
        .unwrap();
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let pick = doc.get_element(pick_entity).unwrap();
    assert_eq!(pick.selected_key(), None);
    assert_eq!(pick.selected_index(), None);
}

#[test]
fn live_select_updates_selectedcontent_on_add_relabel_reorder_and_removal() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><template name="choice">"#,
        r#"<option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body>"#,
        r#"<select id="pick" acacia-items="choices" acacia-item-template="choice">"#,
        r#"<button id="face"><selectedcontent id="shown"></selectedcontent></button></select></body></html>"#,
    );
    let (mut world, canvas) = world(html);
    let collection = UICollectionId::from_name("choices");
    let pick_entity = element(&world, canvas, "pick");

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(1, "Alpha"), collection_record(2, "Beta")],
        )
        .unwrap();
    frame(&mut world);
    {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element_by_id("pick").unwrap();
        let shown = doc.get_element_by_id("shown").unwrap();
        assert_eq!(pick.selected_key(), Some(UICollectionKey::Integer(1)));
        assert_eq!(pick.selected_index(), Some(0));
        assert_eq!(shown.text_content(), "Alpha");
    }

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(1, "Alpha Renamed"), collection_record(2, "Beta")],
        )
        .unwrap();
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("shown")
            .unwrap()
            .text_content(),
        "Alpha Renamed"
    );
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let views = UIWorldViews::new(&world);
        assert_eq!(
            acacia_ui_mount::systems::controls::select::display(
                views.tree(state),
                state.resolve(&world, pick_entity).unwrap()
            ),
            "Alpha Renamed"
        );
    }

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(2, "Beta"), collection_record(1, "Alpha Renamed")],
        )
        .unwrap();
    frame(&mut world);
    {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(doc.get_element_by_id("pick").unwrap().selected_index(), Some(1));
        assert_eq!(doc.get_element_by_id("shown").unwrap().text_content(), "Alpha Renamed");
    }

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[collection_record(2, "Beta")])
        .unwrap();
    frame(&mut world);
    let doc = document_from_world(&mut world, canvas);
    let pick = doc.get_element_by_id("pick").unwrap();
    assert_eq!(pick.selected_key(), Some(UICollectionKey::Integer(2)));
    assert_eq!(pick.selected_index(), Some(0));
    assert_eq!(doc.get_element_by_id("shown").unwrap().text_content(), "Beta");
}

#[test]
fn select_reads_live_optgroup_options_and_respects_disabled_optgroup() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><template name="choice">"#,
        r#"<option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body>"#,
        r#"<select id="pick"><optgroup label="Locked" disabled><option value="locked">Locked</option></optgroup>"#,
        r#"<optgroup id="dyn" label="Live" acacia-items="choices" acacia-item-template="choice">"#,
        r#"</optgroup></select></body></html>"#,
    );
    let (mut world, canvas) = world(html);
    let collection = UICollectionId::from_name("choices");
    let pick_entity = element(&world, canvas, "pick");
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("pick")
            .unwrap()
            .selected_key(),
        None
    );

    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(10, "Live One"), collection_record(20, "Live Two")],
        )
        .unwrap();
    frame(&mut world);
    {
        let doc = document_from_world(&mut world, canvas);
        let pick = doc.get_element_by_id("pick").unwrap();
        assert_eq!(pick.selected_key(), Some(UICollectionKey::Integer(10)));
        assert_eq!(pick.selected_index(), Some(1));
    }
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.resolve(&world, pick_entity).unwrap();
        let views = UIWorldViews::new(&world);
        let view = views.tree(state);
        assert_eq!(acacia_ui_mount::systems::controls::select::options(view, node).len(), 3);
        assert_eq!(acacia_ui_mount::systems::controls::select::eligible(view, node).len(), 2);
    }

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[collection_record(20, "Live Two")])
        .unwrap();
    frame(&mut world);
    let doc = document_from_world(&mut world, canvas);
    let pick = doc.get_element_by_id("pick").unwrap();
    assert_eq!(pick.selected_key(), Some(UICollectionKey::Integer(20)));
    assert_eq!(pick.selected_index(), Some(1));
}

#[test]
fn multiple_select_drops_removed_keys_without_fallback_and_direct_relabel_syncs_selectedcontent() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><template name="choice">"#,
        r#"<option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body>"#,
        r#"<select id="multi" multiple acacia-items="choices" acacia-item-template="choice">"#,
        r#"<button id="mface"><selectedcontent id="mshown"></selectedcontent></button></select>"#,
        r#"<select id="static"><button id="sface"><selectedcontent id="sshown"></selectedcontent></button>"#,
        r#"<option id="sopt" value="a">Alpha</option></select></body></html>"#,
    );
    let (mut world, canvas) = world(html);
    let collection = UICollectionId::from_name("choices");

    {
        let doc = document_from_world(&mut world, canvas);
        doc.replace_collection(collection, &[collection_record(1, "One"), collection_record(2, "Two")])
            .unwrap();
        doc.get_element_by_id("multi")
            .unwrap()
            .set_selected_keys(&[UICollectionKey::Integer(1), UICollectionKey::Integer(2)])
            .unwrap();
    }
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("mshown")
            .unwrap()
            .text_content(),
        "One, Two"
    );

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[collection_record(2, "Two")])
        .unwrap();
    frame(&mut world);
    {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(
            doc.get_element_by_id("multi").unwrap().selected_keys(),
            vec![UICollectionKey::Integer(2)]
        );
        assert_eq!(doc.get_element_by_id("mshown").unwrap().text_content(), "Two");
    }

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[collection_record(3, "Three")])
        .unwrap();
    frame(&mut world);
    {
        let doc = document_from_world(&mut world, canvas);
        assert!(doc.get_element_by_id("multi").unwrap().selected_keys().is_empty());
        assert_eq!(doc.get_element_by_id("mshown").unwrap().text_content(), "");
    }

    document_from_world(&mut world, canvas)
        .get_element_by_id("sopt")
        .unwrap()
        .set_text_content("Alpha Live")
        .unwrap();
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("sshown")
            .unwrap()
            .text_content(),
        "Alpha Live"
    );
}

#[test]
fn option_without_authored_value_keeps_its_key_when_bound_display_text_changes() {
    let (mut world, canvas) = world(
        r#"<select id="pick"><option id="option" acacia-bind-text="label">Alpha</option></select>"#,
    );
    let pick_entity = element(&world, canvas, "pick");

    document_from_world(&mut world, canvas)
        .set_binding(UIBindingId::from_name("label"), UIValue::Text("renamed".into()))
        .unwrap();
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element(pick_entity)
            .unwrap()
            .selected_key(),
        Some(UICollectionKey::Text("Alpha".into()))
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(
            views.tree(state),
            state.resolve(&world, pick_entity).unwrap()
        ),
        "renamed"
    );
}
