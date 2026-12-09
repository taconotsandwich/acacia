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
    let UiValueData::CollectionKey(key) = served_value(&world, read) else {
        panic!("selected key result")
    };
    let published = snapshot(&world);
    assert_eq!(arena_str(published.arena(), key.text), Some("beta"));
    drop(published);
    let rejected = queue(&mut world, |commands| {
        commands.set_selected_index(pick, Some(10))
    });
    frame(&mut world);
    assert_eq!(refused(&world, rejected), UiCommandError::WrongValueKind);
    let opened = queue(&mut world, |commands| commands.open_popup(pick, None));
    frame(&mut world);
    served(&world, opened);
    let state = world.resource::<UiDocumentStore>();
    let state = state.get(canvas).unwrap();
    assert!(state.popups.is_open(
        acacia_ui_mount::systems::controls::select::popup(state.view(), state.resolve(pick).unwrap())
            .unwrap()
    ));
}

#[test]
fn collection_options_preserve_key_selection_and_handles_through_script_reorder() {
    use acacia_ui_api::UiCollectionId;
    let html = r#"<html><head><template name="choice"><option id="option" acacia-item-key="$key" acacia-bind-text="$item.label"></option></template></head><body><select id="pick" acacia-items="choices" acacia-item-template="choice"></select></body></html>"#;
    let (mut world, canvas) = world(html);
    let instance = collection_instance(&world, canvas);
    let collection = UiCollectionId::from_name("choices");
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
        commands.set_selected_key(pick, Some(UiCollectionKey::integer(2)))
    });
    frame(&mut world);
    served(&world, selected);
    let handle = {
        let store = world.resource::<UiDocumentStore>();
        store
            .get(canvas)
            .unwrap()
            .collection_item_handle(pick, &acacia_ui_mount::UiSelectionKey::Integer(2), "option")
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
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        state.collection_item_handle(pick, &acacia_ui_mount::UiSelectionKey::Integer(2), "option"),
        Some(handle)
    );
    assert_eq!(acacia_ui_mount::presentation_selected_index(state, pick), Ok(Some(0)));
    assert!(state.view().is_selected(state.resolve(handle).unwrap()));
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(state.view(), state.resolve(pick).unwrap()),
        "second renamed"
    );
    drop(store);
    let removed = queue(&mut world, |commands| {
        let records = [wire_record(commands, 1, "first")];
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    served(&world, removed);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(acacia_ui_mount::presentation_selected_key(state, pick), Ok(None));
    assert!(state.resolve(handle).is_err());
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
        commands.set_binding(document_instance, UiBindingId::from_name("label"), value)
    });
    frame(&mut world);
    served(&world, written);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_selected_key(state, pick),
        Ok(Some(acacia_ui_mount::UiSelectionKey::Text("Alpha".into())))
    );
    assert_eq!(
        acacia_ui_mount::systems::controls::select::display(state.view(), state.resolve(pick).unwrap()),
        "renamed"
    );
}
