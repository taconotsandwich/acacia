#[test]
fn script_keyed_focus_materializes_a_template_target_and_returns_its_handle() {
    let markup = r#"<html><head><style>list-view { width: 200px; height: 100px; }</style><ui-template name="row"><div data-item-key="$key"><button id="edit">Edit</button></div></ui-template></head><body><list-view id="list" data-items="rows" data-item-template="row" item-height="20"></list-view></body></html>"#;
    let (mut world, canvas) = world(markup);
    let list = element(&world, canvas, "list");
    let instance = collection_instance(&world, canvas);
    let (replace, focus, missing) = queue(&mut world, |commands| {
        let records: Vec<_> = (0..1000)
            .map(|index| commands.record(UiCollectionKey::integer(index), &[]))
            .collect();
        let replace = commands.replace_collection(
            instance,
            acacia_ui_api::UiCollectionId::from_name("rows"),
            &records,
        );
        let focus = commands.try_focus_collection_item(list, UiCollectionKey::integer(500), "edit");
        let missing =
            commands.try_focus_collection_item(list, UiCollectionKey::integer(700), "absent");
        (replace, focus, missing)
    });
    frame(&mut world);
    served(&world, replace);
    let UiCommandResultValueData::Element(focused) = served(&world, focus) else {
        panic!("focus returns an element");
    };
    assert_eq!(refused(&world, missing), UiCommandError::UnknownElement);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.focused_node, Some(state.resolve(focused).unwrap()));
    assert_eq!(
        state.collection_item_handle(list, &crate::UiSelectionKey::Integer(500), "edit"),
        Some(focused)
    );
    assert!(state.collections.projection(0).unwrap().items.len() < 12);
}
