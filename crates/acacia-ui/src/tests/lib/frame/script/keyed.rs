#[test]
fn script_keyed_focus_materializes_a_template_target_and_returns_its_handle() {
    let markup = r#"<!DOCTYPE html><html><head><style>acacia-list-view { width: 200px; height: 100px; }</style><template name="row"><div acacia-item-key="$key" style="height: 20px"><button id="edit">Edit</button></div></template></head><body><acacia-list-view id="list" acacia-items="rows" acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, canvas) = world(markup);
    let list = element(&world, canvas, "list");
    let instance = collection_instance(&world, canvas);
    let (replace, focus, missing) = queue(&mut world, |commands| {
        let records: Vec<_> = (0..1000)
            .map(|index| commands.record(UICollectionKey::integer(index), &[]))
            .collect();
        let replace = commands.replace_collection(
            instance,
            acacia_ui_api::UICollectionId::from_name("rows"),
            &records,
        );
        let focus = commands.try_focus_collection_item(list, UICollectionKey::integer(500), "edit");
        let missing =
            commands.try_focus_collection_item(list, UICollectionKey::integer(700), "absent");
        (replace, focus, missing)
    });
    frame(&mut world);
    served(&world, replace);
    let UICommandResultValueData::Element(focused) = served(&world, focus) else {
        panic!("focus returns an element");
    };
    let focused = u64_to_entity(focused);
    assert_eq!(refused(&world, missing), UICommandError::UnknownElement);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(&world, focused).unwrap()));
    assert_eq!(
        state.collection_item_handle(&world, list, &acacia_ui_mount::UISelectionKey::Integer(500), "edit"),
        Some(focused)
    );
    let list_node = state.resolve(&world, list).unwrap();
    let views = UIWorldViews::new(&world);
    assert!(views.tree(state).element_children(list_node).count() < 12);
}

#[test]
fn keyed_focus_observes_visibility_changed_earlier_in_the_command_batch() {
    let markup = r#"<!DOCTYPE html><html><head><style>acacia-list-view { width: 200px; height: 100px; }</style><template name="row"><div acacia-item-key="$key" style="height: 20px"><input id="edit" acacia-bind-hidden="!$item.editing"></div></template></head><body><acacia-list-view id="list" acacia-items="rows" acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, canvas) = world(markup);
    let list = element(&world, canvas, "list");
    let instance = collection_instance(&world, canvas);
    let write = |commands: &mut UIPresentationCommands, editing| {
        let record = commands.record(
            UICollectionKey::integer(1),
            &[acacia_ui_api::UICollectionFieldValue {
                field: acacia_ui_api::UICollectionFieldId::from_name("editing"),
                value: UIValue::boolean(editing),
            }],
        );
        commands.replace_collection(
            instance,
            acacia_ui_api::UICollectionId::from_name("rows"),
            &[record],
        )
    };
    queue(&mut world, |commands| write(commands, false));
    frame(&mut world);
    let focus = queue(&mut world, |commands| {
        write(commands, true);
        commands.try_focus_collection_item(list, UICollectionKey::integer(1), "edit")
    });
    frame(&mut world);
    let edit = collection_element(&world, canvas, 1, "edit");
    assert_eq!(
        served(&world, focus),
        UICommandResultValueData::Element(entity_to_u64(edit))
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(&world, edit).unwrap()));
}

#[test]
fn focus_observes_visibility_writes_without_bypassing_authored_display() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body><input id="edit" acacia-bind-hidden="!editing"><input id="hidden" style="display: none" acacia-bind-hidden="!editing"></body></html>"#,
    );
    let edit = element(&world, canvas, "edit");
    let hidden = element(&world, canvas, "hidden");
    queue(&mut world, |commands| {
        commands.set_hidden(edit, true);
        commands.set_hidden(hidden, true);
    });
    frame(&mut world);
    let (focus, refused_focus) = queue(&mut world, |commands| {
        commands.set_hidden(edit, false);
        commands.set_hidden(hidden, false);
        (commands.focus(edit), commands.focus(hidden))
    });
    frame(&mut world);
    served(&world, focus);
    assert_eq!(
        refused(&world, refused_focus),
        UICommandError::PropertyNotWritable
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(&world, edit).unwrap()));
}
