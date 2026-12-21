#[test]
fn script_tree_parent_records_and_expansion_work_through_the_document() {
    let markup = COLLECTION_MARKUP
        .replace("acacia-item-key=\"$key\"", "acacia-item-key=\"$key\" style=\"height: 20px\"")
        .replace("<div id=\"list\"", "<acacia-tree-view id=\"list\"")
        .replace("</div></body>", "</acacia-tree-view></body>");
    let (mut world, canvas) = world(&markup);
    let collection = UICollectionId::from_name("rows");
    let parent_key = UICollectionKey::Text("parent".into());
    let child_key = UICollectionKey::Text("child".into());
    let parent = UICollectionRecord::new(parent_key.clone(), vec![UICollectionField::new("label", "Parent")]);
    let child = UICollectionRecord {
        key: child_key.clone(),
        parent: Some(parent_key.clone()),
        fields: vec![UICollectionField::new("label", "Child")],
    };

    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        assert_eq!(doc.replace_collection(collection, &[parent, child]), Ok(true));
        assert_eq!(list.set_tree_expanded(&parent_key, true), Ok(true));
        assert_eq!(list.get_tree_expanded(&parent_key), Ok(true));
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        assert_eq!(list.get_tree_expanded(&parent_key), Ok(true));
        let child_label = doc.find_collection_item(&list, &child_key, "label").unwrap();
        assert_eq!(child_label.text_content(), "Child");
    }
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let records = state.collection_records(collection).unwrap();
    assert_eq!(
        records[1].parent,
        Some(acacia_ui_mount::UISelectionKey::Text("parent".into()))
    );
}
