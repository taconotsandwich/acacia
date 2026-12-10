#[test]
fn script_tree_parent_records_and_expansion_use_the_canonical_command_arena() {
    use acacia_ui_api::{UiCollectionId, UiOptionCollectionKey};
    let markup = COLLECTION_MARKUP
        .replace("acacia-item-key=\"$key\"", "acacia-item-key=\"$key\" style=\"height: 20px\"")
        .replace("<div id=\"list\"", "<acacia-tree-view id=\"list\"")
        .replace("</div></body>", "</acacia-tree-view></body>");
    let (mut world, canvas) = world(&markup);
    let instance = collection_instance(&world, canvas);
    let list = element(&world, canvas, "list");
    let (replace, expand, read) = queue(&mut world, |commands| {
        let parent_key = commands.text_key("parent");
        let child_key = commands.text_key("child");
        let field = acacia_ui_api::UiCollectionFieldId::from_name("label");
        let parent_value = commands.text_value("Parent");
        let child_value = commands.text_value("Child");
        let parent = commands.record(
            parent_key,
            &[acacia_ui_api::UiCollectionFieldValue {
                field,
                value: parent_value,
            }],
        );
        let mut child = commands.record(
            child_key,
            &[acacia_ui_api::UiCollectionFieldValue {
                field,
                value: child_value,
            }],
        );
        child.parent = UiOptionCollectionKey::some(parent_key);
        (
            commands.replace_collection(
                instance,
                UiCollectionId::from_name("rows"),
                &[parent, child],
            ),
            commands.try_set_tree_expanded(list, parent_key, true),
            commands.try_get_tree_expanded(list, parent_key),
        )
    });
    frame(&mut world);
    served(&world, replace);
    served(&world, expand);
    assert!(
        matches!(served(&world, read), UiCommandResultValueData::Boolean(value) if value.get())
    );
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let records = state
        .collection_records(UiCollectionId::from_name("rows"))
        .unwrap();
    assert_eq!(
        records[1].parent,
        Some(acacia_ui_mount::UiSelectionKey::Text("parent".into()))
    );
    let child = state
        .collection_item_handle(list, &acacia_ui_mount::UiSelectionKey::Text("child".into()), "label")
        .unwrap();
    assert_eq!(state.read_text(child), Ok(Some("Child".into())));
}
