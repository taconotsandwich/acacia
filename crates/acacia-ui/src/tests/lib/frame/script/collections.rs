const COLLECTION_MARKUP: &str = r#"<!DOCTYPE html><html><head>
<style>html, body { margin: 0; padding: 0; } #list { width: 180px; height: 40px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }</style>
<template name="row"><div id="row" class="row" acacia-item-key="$key"><label id="label" acacia-bind-text="$item.label"></label></div></template>
</head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#;

fn collection_instance(world: &World, canvas: Entity) -> acacia_ui_api::UIDocumentInstanceId {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .document_instance()
}

fn wire_record(
    commands: &mut UIPresentationCommands,
    key: i64,
    text: &str,
) -> acacia_ui_api::UICollectionRecord {
    let value = commands.text_value(text);
    commands.record(
        UICollectionKey::integer(key),
        &[acacia_ui_api::UICollectionFieldValue {
            field: acacia_ui_api::UICollectionFieldId::from_name("label"),
            value,
        }],
    )
}

fn collection_element(world: &World, canvas: Entity, key: i64, local_id: &str) -> Entity {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    state
        .collection_item_handle(
            world,
            state.element_handle(world, "list").unwrap(),
            &acacia_ui_mount::UISelectionKey::Integer(key),
            local_id,
        )
        .unwrap()
}

#[test]
fn script_collection_commands_address_one_mount_and_reject_invalid_batches() {
    use acacia_ui_api::{
        UICollectionChange, UICollectionChangeData, UICollectionId, UICollectionMove,
        UIOptionCollectionKey,
    };
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let second = add_canvas(&mut world, COLLECTION_MARKUP, 1);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("rows");
    let replace = queue(&mut world, |commands| {
        let record = wire_record(commands, 1, "first");
        commands.replace_collection(instance, collection, &[record])
    });
    frame(&mut world);
    served(&world, replace);
    assert_eq!(
        world
            .resource::<UIDocumentStore>()
            .get(second)
            .unwrap()
            .collection_records(collection),
        Some([].as_slice())
    );
    let label = collection_element(&world, canvas, 1, "label");
    let (read, rejected) = queue(&mut world, |commands| {
        (
            commands.get_text(label),
            commands.apply_collection_diff(
                instance,
                collection,
                &[
                    UICollectionChange::new(UICollectionChangeData::Remove(
                        UICollectionKey::integer(1),
                    )),
                    UICollectionChange::new(UICollectionChangeData::Move(UICollectionMove {
                        key: UICollectionKey::integer(1),
                        after_key: UIOptionCollectionKey::none(),
                    })),
                ],
            ),
        )
    });
    frame(&mut world);
    assert_eq!(served_text(&world, read), "first");
    assert_eq!(
        refused(&world, rejected),
        UICommandError::TransactionRejected
    );
    assert_eq!(collection_element(&world, canvas, 1, "label"), label);
    let (replace, stale) = queue(&mut world, |commands| {
        let record = wire_record(commands, 2, "second");
        (
            commands.replace_collection(instance, collection, &[record]),
            commands.set_text(label, "stale write"),
        )
    });
    frame(&mut world);
    served(&world, replace);
    assert_eq!(refused(&world, stale), UICommandError::StaleGeneration);
    let new = collection_element(&world, canvas, 2, "label");
    let read = queue(&mut world, |commands| commands.get_text(new));
    frame(&mut world);
    assert_eq!(served_text(&world, read), "second");
    let row = collection_element(&world, canvas, 2, "row");
    let store = world.resource::<UIDocumentStore>();
    let rect = acacia_ui_mount::presentation_element_rect(&world, store.get(canvas).unwrap(), row).unwrap();
    assert_eq!(rect.width.get(), 160.0);
    assert_eq!(rect.height.get(), 20.0);
}

#[test]
fn collection_insertion_above_the_viewport_preserves_the_visible_row() {
    use acacia_ui_api::{
        UICollectionChange, UICollectionChangeData, UICollectionId, UICollectionInsert,
        UIOptionCollectionKey,
    };
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("rows");
    queue(&mut world, |commands| {
        let records: Vec<_> = (1..=8)
            .map(|key| wire_record(commands, key, &format!("row {key}")))
            .collect();
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    let list = element(&world, canvas, "list");
    let row = collection_element(&world, canvas, 4, "row");
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
        let node = state.resolve(world, list).unwrap();
        acacia_ui_mount::systems::scroll::scroll_to(world, state, node, [0.0, 60.0]);
    })
    .unwrap();
    let before = {
        let store = world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_element_rect(&world, store.get(canvas).unwrap(), row).unwrap()
    };
    let insert = queue(&mut world, |commands| {
        let record = wire_record(commands, 0, "inserted");
        commands.apply_collection_diff(
            instance,
            collection,
            &[UICollectionChange::new(UICollectionChangeData::Insert(
                UICollectionInsert {
                    after_key: UIOptionCollectionKey::none(),
                    record,
                },
            ))],
        )
    });
    frame(&mut world);
    served(&world, insert);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let after = acacia_ui_mount::presentation_element_rect(&world, state, row).unwrap();
    assert_eq!(before, after);
    let views = UIWorldViews::new(&world);
    assert_eq!(
        views.tree(state).scroll_offset(state.resolve(&world, list).unwrap()),
        [0.0, 80.0]
    );
}

#[test]
fn collection_removal_and_replacement_selection_publish_only_the_committed_selection() {
    use acacia_ui_api::{UICollectionChange, UICollectionChangeData, UICollectionId};
    let markup = COLLECTION_MARKUP
        .replace(
            "<div id=\"list\"",
            "<acacia-list-view aria-multiselectable=\"false\" id=\"list\"",
        )
        .replace("</div></body>", "</acacia-list-view></body>");
    let (mut world, canvas) = world(&markup);
    let instance = collection_instance(&world, canvas);
    let collection = UICollectionId::from_name("rows");
    let list = element(&world, canvas, "list");
    queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "first"),
            wire_record(commands, 2, "second"),
        ];
        commands.replace_collection(instance, collection, &records);
        commands.set_selected_key(list, Some(UICollectionKey::integer(1)));
    });
    frame(&mut world);
    let start = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    let (remove, select) = queue(&mut world, |commands| {
        let remove = commands.apply_collection_diff(
            instance,
            collection,
            &[UICollectionChange::new(UICollectionChangeData::Remove(
                UICollectionKey::integer(1),
            ))],
        );
        let select = commands.set_selected_key(list, Some(UICollectionKey::integer(2)));
        (remove, select)
    });
    frame(&mut world);
    served(&world, remove);
    served(&world, select);
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let selections = stream
        .ui_actions_with_arena().into_iter()
        .filter(|(record, _)| {
            record.event.sequence >= start
                && matches!(record.event.changed(), Some(UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEYS))
                && record.event.subject == acacia_ui_api::UIPropertyId::SELECTED_KEYS.value()
        })
        .collect::<Vec<_>>();
    assert_eq!(selections.len(), 1);
    let acacia_ui_api::UIActionPayloadData::Value(value) =
        selections[0].0.event.payload.data().unwrap()
    else {
        panic!("selection event");
    };
    let Ok(acacia_ui_api::UIValueData::CollectionKeys(keys)) = value.data() else {
        panic!("selection keys");
    };
    assert_eq!(
        arena_slice(selections[0].1, keys).unwrap(),
        vec![UICollectionKey::integer(2)]
    );
}

#[test]
fn batched_collection_queries_keep_order_while_topology_settles_once() {
    use acacia_ui_mount::test_support::{take, Work};
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let instance = collection_instance(&world, canvas);
    let collection = acacia_ui_api::UICollectionId::from_name("rows");
    let list = element(&world, canvas, "list");
    queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "retired"),
            wire_record(commands, 2, "kept"),
        ];
        commands.replace_collection(instance, collection, &records);
    });
    frame(&mut world);
    let retired = collection_element(&world, canvas, 1, "label");
    let kept = collection_element(&world, canvas, 2, "label");
    take();
    let (middle, intermediate, stale, final_text) = queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 2, "middle"),
            wire_record(commands, 3, "temporary"),
        ];
        commands.replace_collection(instance, collection, &records);
        let middle = commands.get_text(kept);
        let intermediate =
            commands.find_collection_item(list, UICollectionKey::integer(3), "label");
        let stale = commands.get_text(retired);
        let records = [
            wire_record(commands, 2, "final"),
            wire_record(commands, 4, "last"),
        ];
        commands.replace_collection(instance, collection, &records);
        (middle, intermediate, stale, commands.get_text(kept))
    });
    frame(&mut world);
    assert_eq!(served_text(&world, middle), "middle");
    assert_eq!(served_text(&world, final_text), "final");
    assert_eq!(refused(&world, stale), UICommandError::StaleGeneration);
    let UICommandResultValueData::Element(temporary) = served(&world, intermediate) else {
        panic!("the intermediate lookup sees its earlier write");
    };
    let temporary = u64_to_entity(temporary);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(
        state.resolve(&world, temporary),
        Err(acacia_ui_mount::UIHandleRefusal::Stale)
    );
    assert!(state.resolve(&world, kept).is_ok());
    let work = take();
    assert_eq!(
        work.iter()
            .filter(|work| matches!(work, Work::Structure(_)))
            .count(),
        1
    );
}
