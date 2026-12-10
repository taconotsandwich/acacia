// -----------------------------------------------------------------------
// The command queue on its own: identities, arena, declarations
// -----------------------------------------------------------------------

#[test]
fn every_builder_answers_the_identity_its_queued_command_carries() {
    let target = UiElementId::new(7, 1);
    let document = UiDocumentInstanceId::new(5);
    let rows = UiCollectionId::from_name("rows");
    let score = UiBindingId::from_name("score");
    let busy = UiStateId::new(3);
    let mut commands = UiPresentationCommands::new();
    let key = commands.text_key("amber");
    let value = commands.text_value("eleven");
    let text = commands.text_property("said");
    let record = commands.record(UiCollectionKey::integer(1), &[]);
    let q = &mut commands;
    let answered = [
        ("get_text", q.get_text(target)),
        ("set_text", q.set_text(target, "new")),
        ("get_number", q.get_number(target)),
        ("set_number", q.set_number(target, 4.0)),
        ("get_checked", q.get_checked(target)),
        ("set_checked", q.set_checked(target, true)),
        ("get_enabled", q.get_enabled(target)),
        ("set_enabled", q.set_enabled(target, false)),
        ("get_visible", q.get_visible(target)),
        ("set_visible", q.set_visible(target, false)),
        ("get_focus_within", q.get_focus_within(target)),
        ("get_selected_index", q.get_selected_index(target)),
        ("set_selected_index", q.set_selected_index(target, Some(1))),
        ("clear_selected_index", q.set_selected_index(target, None)),
        ("get_selected_key", q.get_selected_key(target)),
        ("set_selected_key", q.set_selected_key(target, Some(key))),
        ("clear_selected_key", q.set_selected_key(target, None)),
        ("get_selected_keys", q.get_selected_keys(target)),
        ("set_selected_keys", q.set_selected_keys(target, &[key])),
        ("get_state", q.get_state(target, busy)),
        ("set_state", q.set_state(target, busy, true)),
        ("set_class", q.set_class(target, "loud", true)),
        ("open_popup", q.open_popup(target, Some(target))),
        ("open_modal", q.open_modal(target, Some(target))),
        ("close_popup", q.close_popup(target)),
        ("focus", q.focus(target)),
        ("clear_focus", q.clear_focus(WINDOW)),
        ("move_focus", q.move_focus(WINDOW, UiFocusDirection::Next)),
        ("get_element_rect", q.get_element_rect(target)),
        (
            "scroll_into_view",
            q.scroll_into_view(target, UiScrollAlignment::Start, UiScrollAlignment::End),
        ),
        ("set_scroll_offset", q.set_scroll_offset(target, [0.0, 4.0])),
        ("get_binding", q.get_binding(document, score)),
        ("set_binding", q.set_binding(document, score, value)),
        (
            "apply_bindings",
            q.apply_bindings(document, &[UiBindingUpdate { binding: score, value }]),
        ),
        ("replace_collection", q.replace_collection(document, rows, &[record])),
        (
            "apply_collection_diff",
            q.apply_collection_diff(
                document,
                rows,
                &[UiCollectionChange::new(UiCollectionChangeData::Clear)],
            ),
        ),
        ("hit_test_window", q.hit_test_window(WINDOW, 1.0, 2.0)),
        ("set_text_selection", q.set_text_selection(target, 0, 2)),
        ("try_replace_selection", q.try_replace_selection(target, "typed")),
        ("get", q.get(target, UiPropertyId::TEXT)),
        ("set", q.set(target, UiPropertyId::TEXT, text)),
        ("clear", q.clear(target, UiPropertyId::SELECTED_KEY)),
        ("get_material_property", q.get_material_property(target, "mix")),
        (
            "set_material_property",
            q.set_material_property(target, "mix", UiValue::number(0.5)),
        ),
        ("clear_material_property", q.clear_material_property(target, "mix")),
        ("document_instance", q.document_instance(9)),
        ("find_element", q.find_element(document, "caption")),
        ("find_all", q.find_all(document, ".row")),
        (
            "find_collection_item",
            q.find_collection_item(target, UiCollectionKey::integer(1), "label"),
        ),
        ("collection_count", q.collection_count(document, rows)),
        ("resolve_state", q.resolve_state("busy")),
        (
            "try_focus_collection_item",
            q.try_focus_collection_item(target, UiCollectionKey::integer(1), "label"),
        ),
        ("replace_draw_list", q.replace_draw_list(target, &[])),
        (
            "try_get_tree_expanded",
            q.try_get_tree_expanded(target, UiCollectionKey::integer(1)),
        ),
        (
            "try_set_tree_expanded",
            q.try_set_tree_expanded(target, UiCollectionKey::integer(1), true),
        ),
    ];

    let queued = commands.commands();
    assert_eq!(queued.len(), answered.len(), "every builder queues one command");
    for (index, ((builder, answer), command)) in answered.iter().zip(queued).enumerate() {
        assert_eq!(
            command.command(),
            Ok(*answer),
            "{builder} answers the identity of the command it queued"
        );
        assert_eq!(
            *answer,
            UiCommandId::new(index as u64 + 1),
            "{builder} claims the next identity"
        );
    }
}

#[test]
fn the_queue_arena_holds_the_text_its_commands_name() {
    let mut commands = UiPresentationCommands::new();
    assert!(commands.arena().is_empty());
    commands.set_text(UiElementId::new(7, 1), "hello");

    let Ok(UiPresentationCommandData::TrySet(args)) = commands.commands()[0].data() else {
        panic!("a text write is a property write");
    };
    let Ok(UiPropertyValueData::String(text)) = args.value.data() else {
        panic!("text is written as a string");
    };
    assert_eq!(args.property, UiPropertyId::TEXT);
    assert_eq!(arena_str(commands.arena(), text), Some("hello"));
}

#[test]
fn taking_the_queue_empties_it_and_identities_keep_counting() {
    let target = UiElementId::new(7, 1);
    let mut commands = UiPresentationCommands::new();
    assert!(commands.is_empty(), "a new queue holds nothing");

    let first = commands.set_text(target, "queued");
    assert!(!commands.is_empty());

    let (taken, arena) = commands.take();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].command(), Ok(first));
    assert_eq!(arena.bytes(), b"queued");
    assert!(commands.is_empty(), "taking the queue leaves it empty");
    assert!(commands.arena().is_empty(), "and takes the arena with it");

    let second = commands.get_text(target);
    assert_eq!(
        second,
        UiCommandId::new(first.get() + 1),
        "an identity is never handed out twice"
    );
}

#[test]
fn declarations_are_kept_once_each_in_slot_order() {
    let low = UiElementId::new(2, 1);
    let high = UiElementId::new(9, 1);
    let mut commands = UiPresentationCommands::new();

    assert!(commands.declare_access(high));
    assert!(commands.declare_access(low));
    assert!(!commands.declare_access(high), "a second declaration is not new");
    assert_eq!(commands.declared_access(), [low, high]);
    assert!(commands.declares(low));

    assert!(commands.release_access(low));
    assert!(!commands.release_access(low), "a released element is not declared");
    assert!(!commands.declares(low));
    assert_eq!(commands.declared_access(), [high]);
}

#[test]
fn the_earliest_frame_request_is_handed_over_once() {
    let mut commands = UiPresentationCommands::new();
    assert_eq!(commands.take_frame_request(), None);

    commands.request_frame_after(core::time::Duration::from_secs(9));
    commands.request_frame_after(core::time::Duration::from_secs(3));
    commands.request_frame_after(core::time::Duration::from_secs(5));

    assert_eq!(commands.take_frame_request(), Some(core::time::Duration::from_secs(3)));
    assert_eq!(commands.take_frame_request(), None);
}
