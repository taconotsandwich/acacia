#[test]
fn script_keyed_focus_materializes_a_template_target_and_returns_its_handle() {
    let markup = r#"<!DOCTYPE html><html><head><style>acacia-list-view { width: 200px; height: 100px; }</style><template name="row"><div acacia-item-key="$key" style="height: 20px"><button id="edit">Edit</button></div></template></head><body><acacia-list-view id="list" acacia-items="rows" acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, canvas) = world(markup);
    let collection = UICollectionId::from_name("rows");
    let records: Vec<_> = (0..1000)
        .map(|index| UICollectionRecord::new(index, Vec::new()))
        .collect();

    let (list_entity, focused) = {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        doc.replace_collection(collection, &records).unwrap();
        let focused = doc
            .focus_collection_item(&list, &UICollectionKey::Integer(500), "edit")
            .map(|el| el.entity())
            .expect("focus returns an element");
        assert_eq!(
            doc.focus_collection_item(&list, &UICollectionKey::Integer(700), "absent")
                .err(),
            Some(UICommandError::UnknownElement)
        );
        assert_eq!(
            doc.focus_collection_item(&list, &UICollectionKey::Integer(1000), "edit")
                .err(),
            Some(UICommandError::MissingKey)
        );
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(focused));
        assert_eq!(
            doc.find_collection_item(&list, &UICollectionKey::Integer(500), "edit")
                .map(|el| el.entity()),
            Some(focused)
        );
        (list.entity(), focused)
    };
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element(list_entity).unwrap();
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(focused));
        assert_eq!(
            doc.find_collection_item(&list, &UICollectionKey::Integer(500), "edit")
                .map(|el| el.entity()),
            Some(focused)
        );
    }
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let list_node = state.resolve(&world, list_entity).unwrap();
    let views = UIWorldViews::new(&world);
    assert!(views.tree(state).element_children(list_node).count() < 12);
}

#[test]
fn keyed_focus_observes_visibility_changed_earlier_in_the_same_frame() {
    let markup = r#"<!DOCTYPE html><html><head><style>acacia-list-view { width: 200px; height: 100px; }</style><template name="row"><div acacia-item-key="$key" style="height: 20px"><input id="edit" acacia-bind-hidden="!$item.editing"></div></template></head><body><acacia-list-view id="list" acacia-items="rows" acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, canvas) = world(markup);
    let collection = UICollectionId::from_name("rows");
    let record = |editing: bool| UICollectionRecord::new(1_i64, vec![UICollectionField::new("editing", editing)]);

    document_from_world(&mut world, canvas)
        .replace_collection(collection, &[record(false)])
        .unwrap();
    frame(&mut world);

    let edit_entity = {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        doc.replace_collection(collection, &[record(true)]).unwrap();
        let focused = doc
            .focus_collection_item(&list, &UICollectionKey::Integer(1), "edit")
            .map(|el| el.entity())
            .expect("focus sees the row becoming visible");
        let edit = doc
            .find_collection_item(&list, &UICollectionKey::Integer(1), "edit")
            .unwrap()
            .entity();
        assert_eq!(focused, edit);
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(edit));
        edit
    };
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .active_element()
            .map(|el| el.entity()),
        Some(edit_entity)
    );
}

#[test]
fn focus_observes_visibility_writes_without_bypassing_authored_display() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body><input id="edit" acacia-bind-hidden="!editing"><input id="hidden" style="display: none" acacia-bind-hidden="!editing"></body></html>"#,
    );

    {
        let doc = document_from_world(&mut world, canvas);
        doc.get_element_by_id("edit").unwrap().set_hidden(true).unwrap();
        doc.get_element_by_id("hidden").unwrap().set_hidden(true).unwrap();
    }
    frame(&mut world);

    let edit_entity = {
        let doc = document_from_world(&mut world, canvas);
        let edit = doc.get_element_by_id("edit").unwrap();
        let hidden = doc.get_element_by_id("hidden").unwrap();
        edit.set_hidden(false).unwrap();
        hidden.set_hidden(false).unwrap();
        assert_eq!(edit.focus(), Ok(true));
        assert_eq!(hidden.focus(), Err(UICommandError::PropertyNotWritable));
        assert_eq!(doc.active_element().map(|el| el.entity()), Some(edit.entity()));
        edit.entity()
    };
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .active_element()
            .map(|el| el.entity()),
        Some(edit_entity)
    );
}
