// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_core::engine::EntityBits;
use acacia_window::{
    WindowAccessibility, WindowAccessibilityNodeId,
    WindowAccessibilityRequest, WindowAccessibilityValue,
};

/// Ask of one node what a platform client asks, and run the pass that carries
/// it out.
fn ask(world: &mut World, target: WindowAccessibilityNodeId, request: WindowAccessibilityRequest) {
    world
        .resource_mut::<WindowAccessibility>()
        .request(PRIMARY_WINDOW_ID, target, request);
    ui_accessibility_action_system(world);
}

#[test]
fn read_only_bindings_update_platform_state_and_refuse_accessibility_edits() {
    let (mut world, entity) = accessible_canvas(
        "<!DOCTYPE html><html><body><input id='field' value='node-id' acacia-bind-readonly='locked'></body></html>",
        200,
        100,
        1.0,
    );
    for locked in [true, false] {
        with_canvas_mut(&mut world, entity, |world, state| {
            acacia_ui_mount::set_presentation_binding(
                world,
                state,
                acacia_ui_api::UIBindingId::from_name("locked"),
                acacia_ui_mount::UIBindingValue::boolean(locked),
            )
            .unwrap();
        });
        let update = publish(&mut world).unwrap();
        let id = platform_id(&world, entity, "field");
        let field = stated(&update, id);
        assert_eq!(field.read_only, locked);
        assert!(!field.disabled);
        assert!(field.actions.focus);
        assert_eq!(field.actions.set_text, !locked);
        ask(
            &mut world,
            id,
            WindowAccessibilityRequest::SetText("changed".into()),
        );
        let state = canvas(&world, entity);
        let field_handle = state.element_handle(&world, "field").unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_text(&world, &state, field_handle).unwrap(),
            if locked { "node-id" } else { "changed" },
        );
    }
}

#[test]
fn a_frame_that_settled_the_same_way_states_nothing_new() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    assert!(
        publish(&mut world).is_none(),
        "a frame that changed nothing must not make the platform re-read a whole tree"
    );

    // One control changing is one node changing: the rest of the tree is
    // already what the platform holds.
    let mute = platform_id(&world, entity, "mute");
    ask(&mut world, mute, WindowAccessibilityRequest::Invoke);
    let update = publish(&mut world).expect("a flipped toggle is news");
    assert_eq!(
        update.changed.len(),
        1,
        "only the node whose facts changed is sent again"
    );
    assert_eq!(
        update.changed[0].value,
        WindowAccessibilityValue::Toggle(true)
    );
    assert!(update.removed.is_empty());
}

#[test]
fn what_the_platform_asks_is_what_an_ordinary_interaction_does() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();

    let name = platform_id(&world, entity, "name");
    let go = platform_id(&world, entity, "go");
    let volume = platform_id(&world, entity, "volume");
    ask(&mut world, name, WindowAccessibilityRequest::Focus);
    ask(&mut world, go, WindowAccessibilityRequest::Invoke);
    ask(
        &mut world,
        volume,
        WindowAccessibilityRequest::SetValue(7.0),
    );
    ask(
        &mut world,
        name,
        WindowAccessibilityRequest::SetText("Ada".to_owned()),
    );

    // Focus is seated where a click would have seated it.
    let input = node_index(&world, entity, "#name");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    // The document is what the changes left, read back through the platform.
    let update = publish(&mut world).expect("four changes are news");
    assert_eq!(update.focus, Some(name), "the window names where focus is");
    assert_eq!(
        stated(&update, volume).value,
        WindowAccessibilityValue::Number {
            value: 7.0,
            min: 0.0,
            max: 10.0,
        }
    );
    assert_eq!(
        stated(&update, name).value,
        WindowAccessibilityValue::Text("Ada".to_owned())
    );

    // Every change published the action an ordinary interaction publishes, and
    // no action of its own: an invoke is the click a key's activation is.
    let published: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        published,
        vec![
            ((UIEventId::Focus, UIEventPhase::Start), None),
            ((UIEventId::FocusIn, UIEventPhase::End), None),
            ((UIEventId::Click, UIEventPhase::End), None),
            ((UIEventId::Command, UIEventPhase::End), None),
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::VALUE)),
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT)),
        ]
    );
}

#[test]
fn a_value_the_platform_sets_reaches_a_number_field_and_no_control_without_one() {
    let (mut world, entity) = accessible_canvas(
        "<!DOCTYPE html><html><body><input id='count' type='number' aria-label='count' min='0' max='10' value='4'>\
         <input id='mute' type='checkbox' aria-label='mute'></body></html>",
        200,
        100,
        1.0,
    );
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    let count = node_index(&world, entity, "#count");

    let mute = platform_id(&world, entity, "mute");
    ask(&mut world, mute, WindowAccessibilityRequest::SetValue(1.0));
    let count_id = platform_id(&world, entity, "count");
    ask(&mut world, count_id, WindowAccessibilityRequest::SetValue(7.0));

    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, count).as_deref(),
        Some("7"),
        "a number field shows the number it was set to"
    );
    let published: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.node, record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        published,
        vec![
            (count, (UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE)),
            (count, (UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::VALUE)),
        ],
        "the number field publishes its input and change, and a toggle holds no number to set"
    );
}

#[test]
fn a_client_may_only_act_on_what_it_was_told() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();

    // A node no canvas on this window ever published: a request naming it is
    // dropped rather than landing on whatever now sits at that slot.
    ask(
        &mut world,
        WindowAccessibilityNodeId(u64::MAX),
        WindowAccessibilityRequest::Invoke,
    );
    // A disabled control is inert to a screen reader for the same reason it is
    // inert to a pointer.
    let off = platform_id(&world, entity, "off");
    ask(&mut world, off, WindowAccessibilityRequest::Invoke);

    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .all(|record| record.event.sequence < cursor),
        "neither request may reach the document"
    );
    assert!(
        publish(&mut world).is_none(),
        "and neither may change what the window means"
    );
}

#[test]
fn invoking_a_text_input_through_accessibility_focuses_and_selects_all() {
    let (mut world, entity) = accessible_canvas(
        "<!DOCTYPE html><html><body><input id='field' value='alpha'></body></html>",
        200,
        100,
        1.0,
    );
    publish(&mut world).expect("the first frame states everything");
    let id = platform_id(&world, entity, "field");
    let field = node_index(&world, entity, "#field");

    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, Some(field));
    assert!(state.focus_visible);
    assert_eq!(state.selection(&world).range(), 0..5);
}

#[test]
fn action_on_recycled_collection_row_reaches_it_and_stale_id_is_refused() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        ".row { width: 200px; height: 24px; }",
        "</style><template name=\"row\">",
        "<button id=\"row\" class=\"row\" acacia-item-key=\"$key\" command=\"--pick\" ",
        "acacia-bind-text=\"$item.label\"></button>",
        "</template></head><body>",
        "<acacia-list-view id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></acacia-list-view>",
        "</body></html>",
    );
    let collection = acacia_ui_api::UICollectionId::from_name("items");
    let label = acacia_ui_api::UICollectionFieldId::from_name("label");
    let key = |id: i64| acacia_ui_mount::UISelectionKey::Integer(id);
    let make = |id: i64, text: &str| {
        acacia_ui_mount::UICollectionRecord::new(
            key(id),
            vec![(label, acacia_ui_mount::UIBindingValue::text(text.to_owned()))],
        )
    };

    let (mut world, entity) = accessible_canvas(markup, 300, 200, 1.0);
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(
            world,
            state,
            collection,
            vec![make(1, "First"), make(2, "Second")],
        )
        .unwrap();
    });
    publish(&mut world).expect("first publish");

    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let old_second = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let old_second_platform = platform_id_for(&world, old_second);

    // Release row 2 into the pool, then recycle its slot for row 3 so row 3
    // carries an item generation distinct from the document generation.
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection, vec![make(1, "First")]).unwrap();
    });
    publish(&mut world).expect("shrink publish");

    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(
            world,
            state,
            collection,
            vec![make(1, "First"), make(3, "Third")],
        )
        .unwrap();
    });
    publish(&mut world).expect("recycled publish");

    let doc_gen = canvas(&world, entity).generation();
    let recycled_third = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(3), "row")
        .unwrap();
    assert_eq!(
        recycled_third.index(),
        old_second.index(),
        "slot was reused from the pool"
    );
    assert_ne!(
        recycled_third.generation(),
        doc_gen,
        "recycled row carries its own generation"
    );
    let recycled_platform = platform_id_for(&world, recycled_third);
    assert_ne!(recycled_platform, old_second_platform);

    // An id for the released row must not reach the newer row occupying its slot.
    let stale_cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    ask(&mut world, old_second_platform, WindowAccessibilityRequest::Invoke);
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .all(|record| record.event.sequence < stale_cursor),
        "stale id for released row must be refused after slot reuse"
    );

    // An action request on the recycled row reaches that row.
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    ask(&mut world, recycled_platform, WindowAccessibilityRequest::Invoke);
    let fired: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
        .map(|record| acacia_events::u64_to_entity(record.event.source))
        .collect();
    assert_eq!(fired, vec![recycled_third]);
}

#[test]
fn set_text_selection_and_replace_selected_text_use_keyboard_edit_path() {
    let markup = concat!(
        "<!DOCTYPE html><html><body>",
        "<input id='field' value='hello world' maxlength='12'>",
        "<input id='locked' value='fixed' readonly='true'>",
        "<input id='num' type='number' min='0' max='100' value='12'>",
        "<textarea id='area'>one\ntwo</textarea>",
        "</body></html>",
    );
    let (mut world, entity) = accessible_canvas(markup, 300, 200, 1.0);
    let update = publish(&mut world).expect("first publish");

    let field_id = platform_id(&world, entity, "field");
    let field_run = stated(&update, field_id).children[0];
    let locked_id = platform_id(&world, entity, "locked");
    let locked_run = stated(&update, locked_id).children[0];
    let num_id = platform_id(&world, entity, "num");
    let num_run = stated(&update, num_id).children[0];
    let area_id = platform_id(&world, entity, "area");
    let area_runs = stated(&update, area_id).children.clone();

    // Select "world" (chars 6..11) via SetTextSelection, then replace it.
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: field_run,
                character_index: 6,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: field_run,
                character_index: 11,
            },
        }),
    );
    let field_handle = canvas(&world, entity).element_handle(&world, "field").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text_selection(&world, &canvas(&world, entity), field_handle).unwrap(),
        (6, 11)
    );
    let sel_events: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.event.what(), record.event.changed()))
        .collect();
    assert_eq!(
        sel_events,
        vec![((UIEventId::Change, UIEventPhase::End), Some(UIPropertyId::TEXT_SELECTION))]
    );

    // Replace "world" with "rust" (also verifying single-line strips newlines
    // and maxlength clamps).
    let edit_cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::ReplaceSelectedText("ru\nst".into()),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), field_handle).unwrap(),
        "hello rust"
    );
    let edit_events: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= edit_cursor)
        .map(|record| (record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        edit_events,
        vec![((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT))]
    );

    // Undo steps back through the same history recorded by keyboard edits.
    let field_node = node_index(&world, entity, "#field");
    let undone = with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::systems::controls::field_edit::edit(
            world,
            state,
            field_node,
            acacia_text::TextFieldOp::History(acacia_text::HistoryStep::Back),
        )
    });
    assert_eq!(undone.as_deref(), Some("hello world"));

    // Replacing a non-empty selection with "" deletes only the selection;
    // repeating with "" on a collapsed caret leaves the remaining text intact.
    let update = publish(&mut world).expect("publish after undo");
    let field_run = stated(&update, field_id).children[0];
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: field_run,
                character_index: 5,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: field_run,
                character_index: 11,
            },
        }),
    );
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::ReplaceSelectedText(String::new()),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), field_handle).unwrap(),
        "hello"
    );
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::ReplaceSelectedText(String::new()),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), field_handle).unwrap(),
        "hello"
    );

    // Foreign TextRun id is refused by SetTextSelection.
    ask(
        &mut world,
        field_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: locked_run,
                character_index: 0,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: locked_run,
                character_index: 2,
            },
        }),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text_selection(&world, &canvas(&world, entity), field_handle).unwrap(),
        (5, 5)
    );

    // Read-only field allows SetTextSelection but refuses ReplaceSelectedText.
    ask(
        &mut world,
        locked_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: locked_run,
                character_index: 0,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: locked_run,
                character_index: 5,
            },
        }),
    );
    let locked_handle = canvas(&world, entity).element_handle(&world, "locked").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text_selection(&world, &canvas(&world, entity), locked_handle).unwrap(),
        (0, 5)
    );
    ask(
        &mut world,
        locked_id,
        WindowAccessibilityRequest::ReplaceSelectedText("nope".into()),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), locked_handle).unwrap(),
        "fixed"
    );

    // Number field validates through the field filter and publishes value change.
    ask(
        &mut world,
        num_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: num_run,
                character_index: 0,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: num_run,
                character_index: 2,
            },
        }),
    );
    ask(
        &mut world,
        num_id,
        WindowAccessibilityRequest::ReplaceSelectedText("abc".into()),
    );
    let num_handle = canvas(&world, entity).element_handle(&world, "num").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), num_handle).unwrap(),
        "12",
        "numeric filter rejects non-numeric text"
    );
    let num_cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    ask(
        &mut world,
        num_id,
        WindowAccessibilityRequest::ReplaceSelectedText("42".into()),
    );
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), num_handle).unwrap(),
        "42"
    );
    let num_events: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= num_cursor)
        .map(|record| (record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        num_events,
        vec![
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::TEXT)),
            ((UIEventId::Input, UIEventPhase::End), Some(UIPropertyId::VALUE)),
        ]
    );

    // Textarea accepts multi-line selection across runs and newline replacement.
    ask(
        &mut world,
        area_id,
        WindowAccessibilityRequest::SetTextSelection(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: area_runs[0],
                character_index: 2,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: area_runs[1],
                character_index: 1,
            },
        }),
    );
    ask(
        &mut world,
        area_id,
        WindowAccessibilityRequest::ReplaceSelectedText("X\nY".into()),
    );
    let area_handle = canvas(&world, entity).element_handle(&world, "area").unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_text(&world, &canvas(&world, entity), area_handle).unwrap(),
        "onX\nYwo"
    );
}

#[test]
fn an_already_published_background_control_cannot_be_invoked_after_modal_promotion() {
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_mount::popup::{UIPopupAnchor, UIPopupBehavior};

    let (mut world, entity) = accessible_canvas(
        r#"<input id="background" type="checkbox"><dialog id="dialog"></dialog>"#,
        200,
        100,
        1.0,
    );
    let dialog = node_index(&world, entity, "#dialog");
    let open = |world: &mut World, behavior| {
        with_canvas_mut(world, entity, |world, state| {
            state.open_popup(
                world,
                dialog,
                UIPopupAnchor::Point([0.0, 0.0]),
                UIPopupPlacement {
                    side: UIPopupSide::Bottom,
                    alignment: UIPopupAlignment::Start,
                    offset: UILengthPercentage::ZERO,
                },
                behavior,
            );
        });
    };
    open(&mut world, UIPopupBehavior::menu());
    publish(&mut world).unwrap();
    let id = platform_id(&world, entity, "background");

    open(&mut world, UIPopupBehavior::modal());
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, dialog);
    });
    assert!(publish(&mut world).unwrap().changed.iter().all(|node| node.id != id));

    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    let update = publish(&mut world).unwrap();
    assert_eq!(stated(&update, id).value, WindowAccessibilityValue::Toggle(true));
}

#[test]
fn an_already_published_control_cannot_be_invoked_once_it_turns_inert() {
    let (mut world, entity) = accessible_canvas(r#"<input id="toggle" type="checkbox">"#, 200, 100, 1.0);
    let toggle = node_index(&world, entity, "#toggle");
    let set_inert = |world: &mut World, value: &str| {
        with_canvas_mut(world, entity, |world, state| {
            state.set_value_slot(world, toggle, "inert", value);
        });
    };
    publish(&mut world).unwrap();
    let id = platform_id(&world, entity, "toggle");

    set_inert(&mut world, "");
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    assert!(publish(&mut world).unwrap().removed.contains(&id));

    set_inert(&mut world, "false");
    let restored = publish(&mut world).unwrap();
    assert_eq!(stated(&restored, id).value, WindowAccessibilityValue::Toggle(false));
    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    let update = publish(&mut world).unwrap();
    assert_eq!(stated(&update, id).value, WindowAccessibilityValue::Toggle(true));
}
