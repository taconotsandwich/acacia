const COLLECTION_MARKUP: &str = r#"<!DOCTYPE html><html><head>
<style>html, body { margin: 0; padding: 0; } #list { width: 180px; height: 40px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }</style>
<template name="row"><div id="row" class="row" acacia-item-key="$key"><label id="label" acacia-bind-text="$item.label"></label></div></template>
</head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#;

fn collection_record(key: i64, text: &str) -> UICollectionRecord {
    UICollectionRecord::new(key, vec![UICollectionField::new("label", text)])
}

#[test]
fn script_collection_commands_address_one_mount_and_reject_invalid_batches() {
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let second = add_canvas(&mut world, COLLECTION_MARKUP, 1);
    let collection = UICollectionId::from_name("rows");

    assert_eq!(
        document_from_world(&mut world, canvas).replace_collection(collection, &[collection_record(1, "first")]),
        Ok(true)
    );
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, second).get_collection_count(collection),
        Ok(0)
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        let label = doc
            .find_collection_item(&list, &UICollectionKey::Integer(1), "label")
            .unwrap();
        assert_eq!(label.text_content(), "first");
        assert_eq!(
            doc.apply_collection_diff(
                collection,
                &[
                    UICollectionChange::Remove(UICollectionKey::Integer(1)),
                    UICollectionChange::Move {
                        key: UICollectionKey::Integer(1),
                        after: None,
                    },
                ],
            ),
            Err(UICommandError::TransactionRejected)
        );
        assert_eq!(
            doc.find_collection_item(&list, &UICollectionKey::Integer(1), "label")
                .map(|el| el.entity()),
            Some(label.entity())
        );

        assert_eq!(
            doc.replace_collection(collection, &[collection_record(2, "second")]),
            Ok(true)
        );
        assert_eq!(
            label.set_text_content("stale write"),
            Err(UICommandError::StaleGeneration)
        );
        let new_label = doc
            .find_collection_item(&list, &UICollectionKey::Integer(2), "label")
            .unwrap();
        assert_eq!(new_label.text_content(), "second");
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let list = doc.get_element_by_id("list").unwrap();
    let new_label = doc
        .find_collection_item(&list, &UICollectionKey::Integer(2), "label")
        .unwrap();
    assert_eq!(new_label.text_content(), "second");
    let row = doc
        .find_collection_item(&list, &UICollectionKey::Integer(2), "row")
        .unwrap();
    let rect = row.get_bounding_client_rect();
    assert_eq!(rect.width, 160.0);
    assert_eq!(rect.height, 20.0);
}

#[test]
fn collection_insertion_above_the_viewport_preserves_the_visible_row() {
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let collection = UICollectionId::from_name("rows");
    let records: Vec<_> = (1..=8)
        .map(|key| collection_record(key, &format!("row {key}")))
        .collect();
    document_from_world(&mut world, canvas)
        .replace_collection(collection, &records)
        .unwrap();
    frame(&mut world);

    let before = {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        let row = doc
            .find_collection_item(&list, &UICollectionKey::Integer(4), "row")
            .unwrap();
        assert_eq!(list.set_scroll_offset(Vec2::new(0.0, 60.0)), Ok(true));
        let before = row.get_bounding_client_rect();
        assert_eq!(
            doc.apply_collection_diff(
                collection,
                &[UICollectionChange::Insert {
                    record: collection_record(0, "inserted"),
                    after: None,
                }],
            ),
            Ok(true)
        );
        before
    };
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let list = doc.get_element_by_id("list").unwrap();
    let row = doc
        .find_collection_item(&list, &UICollectionKey::Integer(4), "row")
        .unwrap();
    assert_eq!(before, row.get_bounding_client_rect());
    assert_eq!(list.scroll_offset(), Vec2::new(0.0, 80.0));
}

#[test]
fn collection_removal_and_replacement_selection_publish_only_the_committed_selection() {
    let markup = COLLECTION_MARKUP
        .replace(
            "<div id=\"list\"",
            "<acacia-list-view aria-multiselectable=\"false\" id=\"list\"",
        )
        .replace("</div></body>", "</acacia-list-view></body>");
    let (mut world, canvas) = world(&markup);
    let collection = UICollectionId::from_name("rows");

    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        doc.replace_collection(
            collection,
            &[collection_record(1, "first"), collection_record(2, "second")],
        )
        .unwrap();
        list.set_selected_key(Some(&UICollectionKey::Integer(1))).unwrap();
    }
    frame(&mut world);

    let start = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        doc.apply_collection_diff(
            collection,
            &[UICollectionChange::Remove(UICollectionKey::Integer(1))],
        )
        .unwrap();
        list.set_selected_key(Some(&UICollectionKey::Integer(2))).unwrap();
    }
    frame(&mut world);

    let (_, events) = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_events_since(start, Some(canvas));
    let selections: Vec<_> = events
        .into_iter()
        .filter(|event| event.changed() == Some(UIPropertyId::SELECTED_KEYS))
        .collect();
    assert_eq!(selections.len(), 1);
    assert_eq!(
        selections[0].as_input().map(|input| &input.value),
        Some(&UIValue::CollectionKeys(vec![UICollectionKey::Integer(2)]))
    );
}

#[test]
fn batched_collection_queries_keep_order_while_topology_settles_once() {
    use acacia_ui_mount::test_support::{Work, take};

    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let collection = UICollectionId::from_name("rows");
    document_from_world(&mut world, canvas)
        .replace_collection(
            collection,
            &[collection_record(1, "retired"), collection_record(2, "kept")],
        )
        .unwrap();
    frame(&mut world);
    take();

    let (middle, temporary, stale_write, final_text, kept_entity) = {
        let doc = document_from_world(&mut world, canvas);
        let list = doc.get_element_by_id("list").unwrap();
        let retired = doc
            .find_collection_item(&list, &UICollectionKey::Integer(1), "label")
            .unwrap();
        let kept = doc
            .find_collection_item(&list, &UICollectionKey::Integer(2), "label")
            .unwrap();

        doc.replace_collection(
            collection,
            &[collection_record(2, "middle"), collection_record(3, "temporary")],
        )
        .unwrap();
        let middle = kept.text_content();
        let temporary = doc
            .find_collection_item(&list, &UICollectionKey::Integer(3), "label")
            .expect("the intermediate lookup sees its earlier write")
            .entity();
        let stale_write = retired.set_text_content("stale");

        doc.replace_collection(
            collection,
            &[collection_record(2, "final"), collection_record(4, "last")],
        )
        .unwrap();
        let final_text = kept.text_content();
        (middle, temporary, stale_write, final_text, kept.entity())
    };
    frame(&mut world);

    assert_eq!(middle, "middle");
    assert_eq!(final_text, "final");
    assert_eq!(stale_write, Err(UICommandError::StaleGeneration));
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        state.resolve(&world, temporary),
        Err(acacia_ui_mount::UIHandleRefusal::Stale)
    );
    assert!(state.resolve(&world, kept_entity).is_ok());
    let work = take();
    assert_eq!(
        work.iter().filter(|work| matches!(work, Work::Structure(_))).count(),
        1
    );
}
