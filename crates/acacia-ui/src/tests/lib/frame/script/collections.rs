const COLLECTION_MARKUP: &str = r#"<html><head>
<style>html, body { margin: 0; padding: 0; } #list { width: 180px; height: 40px; overflow-y: scroll; }
.row { display: block; width: 160px; height: 20px; }</style>
<template name="row"><div id="row" class="row" acacia-item-key="$key"><label id="label" acacia-bind-text="$item.label"></label></div></template>
</head><body><div id="list" acacia-items="rows" acacia-item-template="row"></div></body></html>"#;

fn collection_instance(world: &World, canvas: Entity) -> acacia_ui_api::UiDocumentInstanceId {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .document_instance()
}

fn wire_record(
    commands: &mut UiPresentationCommands,
    key: i64,
    text: &str,
) -> acacia_ui_api::UiCollectionRecord {
    let value = commands.text_value(text);
    commands.record(
        UiCollectionKey::integer(key),
        &[acacia_ui_api::UiCollectionFieldValue {
            field: acacia_ui_api::UiCollectionFieldId::from_name("label"),
            value,
        }],
    )
}

fn collection_element(world: &World, canvas: Entity, key: i64, local_id: &str) -> UiElementId {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    state
        .collection_item_handle(
            state.element_handle("list").unwrap(),
            &acacia_ui_mount::UISelectionKey::Integer(key),
            local_id,
        )
        .unwrap()
}

#[test]
fn script_collection_commands_address_one_mount_and_reject_invalid_batches() {
    use acacia_ui_api::{
        UiCollectionChange, UiCollectionChangeData, UiCollectionId, UiCollectionMove,
        UiOptionCollectionKey,
    };
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let second = add_canvas(&mut world, COLLECTION_MARKUP, 1);
    let instance = collection_instance(&world, canvas);
    let collection = UiCollectionId::from_name("rows");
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
                    UiCollectionChange::new(UiCollectionChangeData::Remove(
                        UiCollectionKey::integer(1),
                    )),
                    UiCollectionChange::new(UiCollectionChangeData::Move(UiCollectionMove {
                        key: UiCollectionKey::integer(1),
                        after_key: UiOptionCollectionKey::none(),
                    })),
                ],
            ),
        )
    });
    frame(&mut world);
    assert_eq!(served_text(&world, read), "first");
    assert_eq!(
        refused(&world, rejected),
        UiCommandError::TransactionRejected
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
    assert_eq!(refused(&world, stale), UiCommandError::StaleGeneration);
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
        UiCollectionChange, UiCollectionChangeData, UiCollectionId, UiCollectionInsert,
        UiOptionCollectionKey,
    };
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let instance = collection_instance(&world, canvas);
    let collection = UiCollectionId::from_name("rows");
    queue(&mut world, |commands| {
        let records: Vec<_> = (1..=8)
            .map(|key| wire_record(commands, key, &format!("row {key}")))
            .collect();
        commands.replace_collection(instance, collection, &records)
    });
    frame(&mut world);
    let list = element(&world, canvas, "list");
    let row = collection_element(&world, canvas, 4, "row");
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(canvas).unwrap();
        let node = state.resolve(list).unwrap();
        acacia_ui_mount::systems::scroll::scroll_to(state, node, [0.0, 60.0]);
    }
    let before = {
        let store = world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_element_rect(&world, store.get(canvas).unwrap(), row).unwrap()
    };
    let insert = queue(&mut world, |commands| {
        let record = wire_record(commands, 0, "inserted");
        commands.apply_collection_diff(
            instance,
            collection,
            &[UiCollectionChange::new(UiCollectionChangeData::Insert(
                UiCollectionInsert {
                    after_key: UiOptionCollectionKey::none(),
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
    assert_eq!(
        state
            .view()
            .live_node(state.resolve(list).unwrap())
            .unwrap()
            .state()
            .scroll_offset,
        [0.0, 80.0]
    );
}

#[test]
fn collection_removal_and_replacement_selection_publish_only_the_committed_selection() {
    use acacia_ui_api::{UiCollectionChange, UiCollectionChangeData, UiCollectionId};
    let markup = COLLECTION_MARKUP
        .replace(
            "<div id=\"list\"",
            "<acacia-list-view aria-multiselectable=\"false\" id=\"list\"",
        )
        .replace("</div></body>", "</acacia-list-view></body>");
    let (mut world, canvas) = world(&markup);
    let instance = collection_instance(&world, canvas);
    let collection = UiCollectionId::from_name("rows");
    let list = element(&world, canvas, "list");
    queue(&mut world, |commands| {
        let records = [
            wire_record(commands, 1, "first"),
            wire_record(commands, 2, "second"),
        ];
        commands.replace_collection(instance, collection, &records);
        commands.set_selected_key(list, Some(UiCollectionKey::integer(1)));
    });
    frame(&mut world);
    let start = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    let (remove, select) = queue(&mut world, |commands| {
        let remove = commands.apply_collection_diff(
            instance,
            collection,
            &[UiCollectionChange::new(UiCollectionChangeData::Remove(
                UiCollectionKey::integer(1),
            ))],
        );
        let select = commands.set_selected_key(list, Some(UiCollectionKey::integer(2)));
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
                && matches!(record.event.changed(), Some(UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEYS))
                && record.event.subject == acacia_ui_api::UiPropertyId::SELECTED_KEYS.value()
        })
        .collect::<Vec<_>>();
    assert_eq!(selections.len(), 1);
    let acacia_ui_api::UiActionPayloadData::Value(value) =
        selections[0].0.event.payload.data().unwrap()
    else {
        panic!("selection event");
    };
    let Ok(acacia_ui_api::UiValueData::CollectionKeys(keys)) = value.data() else {
        panic!("selection keys");
    };
    assert_eq!(
        arena_slice(selections[0].1, keys).unwrap(),
        vec![UiCollectionKey::integer(2)]
    );
}

#[test]
fn batched_collection_queries_keep_order_while_topology_settles_once() {
    use acacia_ui_mount::test_support::{take, Work};
    let (mut world, canvas) = world(COLLECTION_MARKUP);
    let instance = collection_instance(&world, canvas);
    let collection = acacia_ui_api::UiCollectionId::from_name("rows");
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
            commands.find_collection_item(list, UiCollectionKey::integer(3), "label");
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
    assert_eq!(refused(&world, stale), UiCommandError::StaleGeneration);
    let UiCommandResultValueData::Element(temporary) = served(&world, intermediate) else {
        panic!("the intermediate lookup sees its earlier write");
    };
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    assert_eq!(state.resolve(temporary), Err(acacia_ui_mount::UIHandleRefusal::Stale));
    assert!(state.resolve(kept).is_ok());
    let work = take();
    assert_eq!(
        work.iter()
            .filter(|work| matches!(work, Work::Structure(_)))
            .count(),
        1
    );
}
