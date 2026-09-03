// -----------------------------------------------------------------------
// The command queue: one request, one answer
// -----------------------------------------------------------------------

/// One of every control the presentation surface drives, plus a writable text
/// run and the two selection modes an element can declare.
const CONTROLS: &str = concat!(
    r#"<html><body>"#,
    r#"<toggle id="switch"></toggle>"#,
    r#"<slider id="volume" min="0" max="10" value="4"></slider>"#,
    r#"<button id="go">Go</button>"#,
    r#"<input id="field" type="text"></input>"#,
    r#"<label id="caption">old</label>"#,
    r#"<div id="group"><span>one</span><span>two</span></div>"#,
    r#"<div id="menu" selection-mode="single"></div>"#,
    r#"<div id="tags" selection-mode="multiple"></div>"#,
    r#"</body></html>"#,
);

/// A document whose slots cover the binding kinds a script writes.
const BOUND: &str = concat!(
    r#"<html><body>"#,
    r#"<label id="score" data-bind-text="score">0</label>"#,
    r#"<toggle id="mute" data-bind-checked="muted"></toggle>"#,
    r#"<slider id="volume" min="0" max="10" value="4" data-bind-value="level"></slider>"#,
    r#"</body></html>"#,
);

#[test]
fn every_queued_command_is_answered_once_by_its_own_identity() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");

    let (read, write, gone) = queue(&mut world, |commands| {
        (
            commands.get_text(caption),
            commands.set_checked(switch, true),
            // An identity no mount ever handed out: still a command, so still
            // an answer.
            commands.get_text(UiElementId::NONE),
        )
    });
    frame(&mut world);

    assert_eq!(
        snapshot(&world).command_results().len(),
        3,
        "three requests are three answers"
    );
    assert_ne!(read, write);
    assert_ne!(write, gone);
    assert_eq!(served_text(&world, read), "old");
    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(refused(&world, gone), UiCommandError::UnknownElement);
}

#[test]
fn a_command_identity_is_never_reused_across_frames() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let first = queue(&mut world, |commands| commands.get_text(caption));
    frame(&mut world);
    let second = queue(&mut world, |commands| commands.get_text(caption));
    frame(&mut world);

    assert_ne!(
        first, second,
        "the identity counter survives the frame that drained the queue, so a \
         late result can never be matched to a later request"
    );
    assert!(
        snapshot(&world).result(first).is_none(),
        "a frame publishes the results it retired, not the ones before it"
    );
}

#[test]
fn a_write_is_visible_to_a_read_queued_behind_it_in_the_same_frame() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let (write, read) = queue(&mut world, |commands| {
        (commands.set_text(caption, "new"), commands.get_text(caption))
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(
        served_text(&world, read),
        "new",
        "commands apply in the order they were written, so the frame's own \
         write is what the read behind it sees"
    );
}

#[test]
fn a_handle_from_an_earlier_mount_is_refused_as_stale_not_as_unknown() {
    let (mut world, canvas) = world(CONTROLS);
    let live = element(&world, canvas, "caption");
    let stale = UiElementId::new(live.slot, live.generation.wrapping_add(1));

    let (unknown, expired) = queue(&mut world, |commands| {
        (
            commands.get_text(UiElementId::NONE),
            commands.get_text(stale),
        )
    });
    frame(&mut world);

    assert_eq!(
        refused(&world, unknown),
        UiCommandError::UnknownElement,
        "an identity outside every mounted range names no element at all"
    );
    assert_eq!(
        refused(&world, expired),
        UiCommandError::StaleGeneration,
        "an identity inside a live range but of an earlier mount names an \
         element that is gone, which is a different answer"
    );
}

#[test]
fn a_remount_makes_the_handles_it_replaced_stale() {
    let (mut world, canvas) = world(CONTROLS);
    let before = element(&world, canvas, "caption");

    let replacement = crate::tests::document(CONTROLS.replace("old", "fresh").as_str());
    crate::systems::replace_canvas_state_document(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .expect("the canvas is mounted"),
        &replacement,
    );

    let read = queue(&mut world, |commands| commands.get_text(before));
    frame(&mut world);

    assert_eq!(refused(&world, read), UiCommandError::StaleGeneration);
    let after = element(&world, canvas, "caption");
    assert_ne!(after, before, "a remount hands out fresh identities");
}

#[test]
fn a_control_refuses_a_facet_it_does_not_have() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");

    let wrong = queue(&mut world, |commands| commands.get_checked(caption));
    frame(&mut world);

    assert_eq!(
        refused(&world, wrong),
        UiCommandError::WrongValueKind,
        "a label is not a toggle, and asking it whether it is checked is \
         refused rather than answered with a default"
    );
}

#[test]
fn a_command_the_manifest_declares_but_this_runtime_does_not_implement_is_refused() {
    use acacia_ui_api::{
        UiCommandPopupAnchor, UiCommandTarget, UiCommandTargetScroll, UiOptionElementId,
        UiPresentationCommand, UiPresentationCommandData, UiScrollAlignment,
    };

    let (world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let command = UiCommandId::new(1);
    let target = UiCommandTarget {
        command,
        element: caption,
    };
    let declared = [
        (
            "open a popup",
            UiPresentationCommandData::TryOpenPopup(UiCommandPopupAnchor {
                command,
                popup: caption,
                anchor: UiOptionElementId::none(),
            }),
        ),
        (
            "close a popup",
            UiPresentationCommandData::TryClosePopup(target),
        ),
        (
            "scroll into view",
            UiPresentationCommandData::TryScrollIntoView(UiCommandTargetScroll {
                command,
                element: caption,
                block: UiScrollAlignment::Nearest,
                inline: UiScrollAlignment::Nearest,
            }),
        ),
    ];

    for (what, data) in declared {
        let mut out = UiMessageArena::new();
        let resources = world.resources();
        let mut store = resources
            .borrow_mut::<UiDocumentStore>()
            .expect("the store is present");
        let results = super::apply::apply_commands(
            &world,
            &mut store,
            None,
            &[UiPresentationCommand::new(data)],
            &[],
            &mut out,
        );
        assert_eq!(
            results
                .first()
                .expect("one command is one result")
                .error
                .get(),
            Some(UiCommandError::PropertyNotWritable),
            "the manifest declares how to {what} and this runtime does not \
             implement it, which is refused in the closed terms rather than \
             silently dropped"
        );
    }
}

// -----------------------------------------------------------------------
// Selection
// -----------------------------------------------------------------------

#[test]
fn a_selected_index_is_written_and_read_back_through_the_queue() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");

    let (write, read) = queue(&mut world, |commands| {
        (
            commands.set_selected_index(menu, Some(2)),
            commands.get_selected_index(menu),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(served_value(&world, read), UiValueData::Integer(2));

    let cleared = queue(&mut world, |commands| {
        commands.set_selected_index(menu, None);
        commands.get_selected_index(menu)
    });
    frame(&mut world);
    assert_eq!(
        served_value(&world, cleared),
        UiValueData::None,
        "clearing a selection is a selection of nothing, not a refusal"
    );
}

#[test]
fn a_text_selected_key_survives_the_queue_that_carried_it() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");

    let (write, read) = queue(&mut world, |commands| {
        let key = commands.text_key("green");
        (
            commands.set_selected_key(menu, Some(key)),
            commands.get_selected_key(menu),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    let published = snapshot(&world);
    let UiCommandResultValueData::Value(value) = served(&world, read) else {
        panic!("a selected key reads back as a value");
    };
    let UiValueData::CollectionKey(key) = value.data().expect("the value decodes") else {
        panic!("the value is a collection key");
    };
    assert_eq!(
        arena_str(published.arena(), key.text),
        Some("green"),
        "the key was written into the queue's arena and read back out of the \
         snapshot's own, so neither reference outlives what it names"
    );
}

#[test]
fn selected_keys_round_trip_as_a_set() {
    let (mut world, canvas) = world(CONTROLS);
    let tags = element(&world, canvas, "tags");

    let read = queue(&mut world, |commands| {
        let keys = [
            commands.text_key("red"),
            UiCollectionKey::integer(7),
            commands.text_key("blue"),
        ];
        commands.set_selected_keys(tags, &keys);
        commands.get_selected_keys(tags)
    });
    frame(&mut world);

    let published = snapshot(&world);
    let UiCommandResultValueData::Value(value) = served(&world, read) else {
        panic!("selected keys read back as a value");
    };
    let UiValueData::CollectionKeys(keys) = value.data().expect("the value decodes") else {
        panic!("the value is a key list");
    };
    let keys = arena_slice(published.arena(), keys).expect("the key list decodes");
    let spelled: Vec<String> = keys
        .iter()
        .map(|key| match key.kind {
            acacia_ui_api::UiCollectionKeyKind::Integer => key.integer.to_string(),
            acacia_ui_api::UiCollectionKeyKind::Text => arena_str(published.arena(), key.text)
                .expect("a text key names the snapshot's arena")
                .to_owned(),
        })
        .collect();
    assert_eq!(spelled, ["red", "7", "blue"]);
}

#[test]
fn a_single_selection_element_refuses_a_multiple_selection_write() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");

    let refusal = queue(&mut world, |commands| {
        let keys = [UiCollectionKey::integer(1), UiCollectionKey::integer(2)];
        commands.set_selected_keys(menu, &keys)
    });
    frame(&mut world);

    assert_eq!(
        refused(&world, refusal),
        UiCommandError::PropertyNotWritable,
        "what an element can select is what it declared, and the queue does \
         not widen it"
    );
}

// -----------------------------------------------------------------------
// Custom states
// -----------------------------------------------------------------------

#[test]
fn a_custom_state_is_set_and_read_back_by_identity() {
    let (mut world, canvas) = world(CONTROLS);
    let go = element(&world, canvas, "go");
    let busy = acacia_ui_style::intern_custom_state("busy");
    let idle = acacia_ui_style::intern_custom_state("idle");

    let (set, held, other) = queue(&mut world, |commands| {
        (
            commands.set_state(go, busy, true),
            commands.get_state(go, busy),
            commands.get_state(go, idle),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, set), UiCommandResultValueData::None);
    assert!(served_bool(&world, held));
    assert!(
        !served_bool(&world, other),
        "a state nobody set is off rather than absent"
    );

    let cleared = queue(&mut world, |commands| {
        commands.set_state(go, busy, false);
        commands.get_state(go, busy)
    });
    frame(&mut world);
    assert!(!served_bool(&world, cleared));
}

// -----------------------------------------------------------------------
// Bindings
// -----------------------------------------------------------------------

#[test]
fn a_binding_reads_back_what_the_frame_committed_into_it() {
    let (mut world, canvas) = world(BOUND);
    let score = element(&world, canvas, "score");

    let read = queue(&mut world, |commands| {
        let value = commands.text_value("9");
        commands.set_binding(UiBindingId::from_name("score"), value);
        commands.get_binding(UiBindingId::from_name("score"))
    });
    frame(&mut world);

    let published = snapshot(&world);
    let UiCommandResultValueData::Binding(readback) = served(&world, read) else {
        panic!("a binding read answers with a readback");
    };
    assert_eq!(readback.binding, UiBindingId::from_name("score"));
    let UiValueData::Text(text) = readback.value.data().expect("the value decodes") else {
        panic!("the slot holds text");
    };
    assert_eq!(arena_str(published.arena(), text), Some("9"));
    drop(published);

    let element_text = queue(&mut world, |commands| commands.get_text(score));
    frame(&mut world);
    assert_eq!(
        served_text(&world, element_text),
        "9",
        "writing the slot drove the element that bound it"
    );
}

#[test]
fn a_binding_no_document_declares_is_refused() {
    let (mut world, _canvas) = world(BOUND);

    let missing = queue(&mut world, |commands| {
        commands.get_binding(UiBindingId::from_name("nothing-declares-this"))
    });
    frame(&mut world);

    assert_eq!(refused(&world, missing), UiCommandError::UnknownElement);
}

#[test]
fn a_rejected_batch_publishes_one_refusal_and_applies_nothing() {
    let (mut world, canvas) = world(BOUND);
    let score = element(&world, canvas, "score");

    // The first update is well typed and the second is not: a colour is not
    // something a checked slot can hold.
    let batch = queue(&mut world, |commands| {
        let good = UiBindingUpdate {
            binding: UiBindingId::from_name("score"),
            value: commands.text_value("42"),
        };
        let bad = UiBindingUpdate {
            binding: UiBindingId::from_name("muted"),
            value: UiValue::color([1.0, 0.0, 0.0, 1.0]),
        };
        commands.apply_bindings(&[good, bad])
    });
    frame(&mut world);

    assert_eq!(
        snapshot(&world).command_results().len(),
        1,
        "a batch is one command and one result, whatever it holds"
    );
    assert_eq!(refused(&world, batch), UiCommandError::TransactionRejected);

    let after = queue(&mut world, |commands| commands.get_text(score));
    frame(&mut world);
    assert_eq!(
        served_text(&world, after),
        "0",
        "the well-typed half of a rejected transaction is not applied either"
    );
}

#[test]
fn an_accepted_batch_applies_every_update_together() {
    let (mut world, canvas) = world(BOUND);
    let score = element(&world, canvas, "score");
    let mute = element(&world, canvas, "mute");

    let batch = queue(&mut world, |commands| {
        let updates = [
            UiBindingUpdate {
                binding: UiBindingId::from_name("score"),
                value: commands.text_value("42"),
            },
            UiBindingUpdate {
                binding: UiBindingId::from_name("muted"),
                value: UiValue::boolean(true),
            },
        ];
        commands.apply_bindings(&updates)
    });
    frame(&mut world);
    assert_eq!(served(&world, batch), UiCommandResultValueData::None);

    let (text, checked) = queue(&mut world, |commands| {
        (commands.get_text(score), commands.get_checked(mute))
    });
    frame(&mut world);
    assert_eq!(served_text(&world, text), "42");
    assert!(served_bool(&world, checked));
}
