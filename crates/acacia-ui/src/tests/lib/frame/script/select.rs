#[test]
fn script_select_writes_and_reads_the_same_canonical_option_record() {
    let (mut world, canvas) = world(
        r#"<select id="pick"><option value="alpha">Alpha</option><option value="beta">Beta</option></select>"#,
    );
    let pick = element(&world, canvas, "pick");
    let (write, read) = queue(&mut world, |commands| {
        (
            commands.set_selected_index(pick, Some(1)),
            commands.get_selected_key(pick),
        )
    });
    frame(&mut world);
    served(&world, write);
    let UIValueData::CollectionKey(key) = served_value(&world, read) else {
        panic!("selected key result")
    };
    let published = snapshot(&world);
    assert_eq!(arena_str(published.arena(), key.text), Some("beta"));
    drop(published);
    let rejected = queue(&mut world, |commands| {
        commands.set_selected_index(pick, Some(10))
    });
    frame(&mut world);
    assert_eq!(refused(&world, rejected), UICommandError::WrongValueKind);
    let opened = queue(&mut world, |commands| commands.open_popup(pick, None));
    frame(&mut world);
    served(&world, opened);
    let state = world.resource::<UIDocumentStore>();
    let state = state.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    assert!(state.popups.is_open(
        acacia_ui_mount::systems::controls::select::popup(views.tree(state), state.resolve(&world, pick).unwrap())
            .unwrap()
    ));
}

#[test]
fn collection_options_preserve_key_selection_and_handles_through_script_reorder() {
    use acacia_ui_api::UICollectionId;
    let html = r#"<!DOCTYPE html><html><head><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head><body><select id="pick" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let (mut world, canvas) = world(html);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("choices");
    let pick = element(&world, canvas, "pick");
    let replace = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "first"),
            wire_record(commands, 2, "second"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, replace);
    let selected = queue(&mut world, |commands| {
        commands.set_selected_key(pick, Some(UICollectionKey::integer(2)))
    });
    frame(&mut world);
    served(&world, selected);
    let handle = {
        let store = world.resource::<UIDocumentStore>();
        store
            .get(canvas)
            .unwrap()
            .collection_item_handle(&world, pick, &acacia_ui_mount::UISelectionKey::Integer(2), "option")
            .unwrap()
    };
    let reordered = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 2, "second renamed"),
            wire_record(commands, 1, "first"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, reordered);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    assert_eq!(
        state.collection_item_handle(&world, pick, &acacia_ui_mount::UISelectionKey::Integer(2), "option"),
        Some(handle)
    );
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, pick),
        Ok(Some(0))
    );
    assert!(view.is_selected(state.resolve(&world, handle).unwrap()));
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(view, state.resolve(&world, pick).unwrap()),
        "second renamed"
    );
    drop(views);
    drop(store);
    let removed = queue(&mut world, |commands| {
        let records = [wire_record(commands, 1, "first")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, removed);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    assert_eq!(
        acacia_ui_mount::presentation_selected_key(&world, state, pick),
        Ok(Some(acacia_ui_mount::UISelectionKey::Integer(1)))
    );
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, pick),
        Ok(Some(0))
    );
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(
            views.tree(state),
            state.resolve(&world, pick).unwrap()
        ),
        "first"
    );
    assert!(state.resolve(&world, handle).is_err());
    drop(views);
    drop(store);
    let cleared = queue(&mut world, |commands| {
        commands.replace_collection(instance, collection, &[])
    });
    frame(&mut world);
    served(&world, cleared);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(acacia_ui_mount::presentation_selected_key(&world, state, pick), Ok(None));
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, pick),
        Ok(None)
    );
}

#[test]
fn live_select_updates_selectedcontent_on_add_relabel_reorder_and_removal() {
    use acacia_ui_api::UICollectionId;
    let html = concat!(
        r#"<!DOCTYPE html><html><head><template name="choice">"#,
        r#"<option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body>"#,
        r#"<select id="pick" acacia-items="choices" acacia-item-template="choice">"#,
        r#"<button id="face"><selectedcontent id="shown"></selectedcontent></button></select></body></html>"#,
    );
    let (mut world, canvas) = world(html);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("choices");
    let pick = element(&world, canvas, "pick");
    let shown = element(&world, canvas, "shown");

    let populated = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "Alpha"),
            wire_record(commands, 2, "Beta"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, populated);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_key(&world, state, pick),
            Ok(Some(acacia_ui_mount::UISelectionKey::Integer(1)))
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(&world, state, pick),
            Ok(Some(0))
        );
        assert_eq!(state.read_text(&world, shown).unwrap().as_deref(), Some("Alpha"));
    }

    let relabelled = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "Alpha Renamed"),
            wire_record(commands, 2, "Beta"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, relabelled);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let views = UIWorldViews::new(&world);
        assert_eq!(
            state.read_text(&world, shown).unwrap().as_deref(),
            Some("Alpha Renamed")
        );
        assert_eq!(
            acacia_ui_mount::systems::controls::select::display(
                views.tree(state),
                state.resolve(&world, pick).unwrap()
            ),
            "Alpha Renamed"
        );
    }

    let reordered = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 2, "Beta"),
            wire_record(commands, 1, "Alpha Renamed"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, reordered);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(&world, state, pick),
            Ok(Some(1))
        );
        assert_eq!(
            state.read_text(&world, shown).unwrap().as_deref(),
            Some("Alpha Renamed")
        );
    }

    let removed = queue(&mut world, |commands| {
        let records = [wire_record(commands, 2, "Beta")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, removed);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_key(&world, state, pick),
        Ok(Some(acacia_ui_mount::UISelectionKey::Integer(2)))
    );
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, pick),
        Ok(Some(0))
    );
    assert_eq!(state.read_text(&world, shown).unwrap().as_deref(), Some("Beta"));
}

#[test]
fn select_reads_live_optgroup_options_and_respects_disabled_optgroup() {
    use acacia_ui_api::UICollectionId;
    let html = concat!(
        r#"<!DOCTYPE html><html><head><template name="choice">"#,
        r#"<option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option>"#,
        r#"</template></head><body>"#,
        r#"<select id="pick"><optgroup label="Locked" disabled><option value="locked">Locked</option></optgroup>"#,
        r#"<optgroup id="dyn" label="Live" acacia-items="choices" acacia-item-template="choice">"#,
        r#"</optgroup></select></body></html>"#,
    );
    let (mut world, canvas) = world(html);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("choices");
    let pick = element(&world, canvas, "pick");
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(acacia_ui_mount::presentation_selected_key(&world, state, pick), Ok(None));
    }

    let populated = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 10, "Live One"),
            wire_record(commands, 20, "Live Two"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, populated);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.resolve(&world, pick).unwrap();
        let views = UIWorldViews::new(&world);
        let view = views.tree(state);
        assert_eq!(acacia_ui_mount::systems::controls::select::options(view, node).len(), 3);
        assert_eq!(acacia_ui_mount::systems::controls::select::eligible(view, node).len(), 2);
        assert_eq!(
            acacia_ui_mount::presentation_selected_key(&world, state, pick),
            Ok(Some(acacia_ui_mount::UISelectionKey::Integer(10)))
        );
        assert_eq!(
            acacia_ui_mount::presentation_selected_index(&world, state, pick),
            Ok(Some(1))
        );
    }

    let removed_first = queue(&mut world, |commands| {
        let records = [wire_record(commands, 20, "Live Two")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, removed_first);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_key(&world, state, pick),
        Ok(Some(acacia_ui_mount::UISelectionKey::Integer(20)))
    );
    assert_eq!(
        acacia_ui_mount::presentation_selected_index(&world, state, pick),
        Ok(Some(1))
    );
}

#[test]
fn multiple_select_drops_removed_keys_without_fallback_and_direct_relabel_syncs_selectedcontent() {
    use acacia_ui_api::UICollectionId;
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
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("choices");
    let multi = element(&world, canvas, "multi");
    let mshown = element(&world, canvas, "mshown");
    let sopt = element(&world, canvas, "sopt");
    let sshown = element(&world, canvas, "sshown");

    let populated = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "One"),
            wire_record(commands, 2, "Two"),
        ];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, populated);
    let selected = queue(&mut world, |commands| {
        commands.set_selected_keys(multi, &[UICollectionKey::integer(1), UICollectionKey::integer(2)])
    });
    frame(&mut world);
    served(&world, selected);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.read_text(&world, mshown).unwrap().as_deref(), Some("One, Two"));
    }

    let shrink = queue(&mut world, |commands| {
        let records = [wire_record(commands, 2, "Two")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, shrink);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(&world, state, multi),
            Ok(vec![acacia_ui_mount::UISelectionKey::Integer(2)])
        );
        assert_eq!(state.read_text(&world, mshown).unwrap().as_deref(), Some("Two"));
    }

    let drop_selected = queue(&mut world, |commands| {
        let records = [wire_record(commands, 3, "Three")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, drop_selected);
    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_selected_keys(&world, state, multi),
            Ok(Vec::new())
        );
        assert_eq!(state.read_text(&world, mshown).unwrap().as_deref(), Some(""));
    }

    let relabel = queue(&mut world, |commands| commands.set_text(sopt, "Alpha Live"));
    frame(&mut world);
    served(&world, relabel);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.read_text(&world, sshown).unwrap().as_deref(), Some("Alpha Live"));
}

#[test]
fn option_without_authored_value_keeps_its_key_when_bound_display_text_changes() {
    let (mut world, canvas) = world(
        r#"<select id="pick"><option id="option" acacia-bind-text="label">Alpha</option></select>"#,
    );
    let pick = element(&world, canvas, "pick");
    let document_instance = collection_instance(&world, canvas);
    let written = queue(&mut world, |commands| {
        let value = commands.text_value("renamed");
        commands.set_binding(document_instance, UIBindingId::from_name("label"), value)
    });
    frame(&mut world);
    served(&world, written);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    assert_eq!(
        acacia_ui_mount::presentation_selected_key(&world, state, pick),
        Ok(Some(acacia_ui_mount::UISelectionKey::Text("Alpha".into())))
    );
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(
            views.tree(state),
            state.resolve(&world, pick).unwrap()
        ),
        "renamed"
    );
}
