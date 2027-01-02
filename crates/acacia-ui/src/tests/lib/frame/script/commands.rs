use acacia_core::engine::EntityBits;

// -----------------------------------------------------------------------
// Direct DOM operations: immediate reads, writes, selection, states, bindings
// -----------------------------------------------------------------------

/// One of every control the presentation surface drives, plus a writable text
/// run and the two selection modes an element can declare.
const CONTROLS: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<input id="switch" type="checkbox">"#,
    r#"<input id="volume" type="range" min="0" max="10" value="4">"#,
    r#"<button id="go">Go</button>"#,
    r#"<input id="field" type="text">"#,
    r#"<label id="caption">old</label>"#,
    r#"<div id="group"><span>one</span><span>two</span></div>"#,
    r#"<acacia-list-view id="menu" aria-multiselectable="false"></acacia-list-view>"#,
    r#"<acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view>"#,
    r#"</body></html>"#,
);

/// A document whose slots cover the binding kinds a script writes.
const BOUND: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<label id="score" acacia-bind-text="score">0</label>"#,
    r#"<input id="mute" type="checkbox" acacia-bind-checked="muted">"#,
    r#"<input id="volume" type="range" min="0" max="10" value="4" acacia-bind-value="level">"#,
    r#"</body></html>"#,
);

#[test]
fn dom_reads_writes_and_unknown_lookups_reflect_live_state() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        let switch = doc.get_element_by_id("switch").unwrap();

        assert_eq!(caption.text_content(), "old");
        assert_eq!(switch.set_checked(true), Ok(()));
        assert!(switch.checked());
        assert!(doc.get_element(Entity::PLACEHOLDER).is_none());
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(doc.get_element_by_id("caption").unwrap().text_content(), "old");
        assert!(doc.get_element_by_id("switch").unwrap().checked());
    }

    let unmounted = document_from_world(&mut world, Entity::PLACEHOLDER);
    assert!(!unmounted.is_mounted());
    assert!(unmounted.get_element_by_id("caption").is_none());
    assert_eq!(
        unmounted.set_binding(UIBindingId::from_name("score"), UIValue::Text("x".into())),
        Err(UICommandError::UnknownElement)
    );
}

#[test]
fn element_writes_persist_and_overwrite_cleanly_across_frames() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        assert_eq!(caption.set_text_content("first"), Ok(()));
    }
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("caption")
            .unwrap()
            .text_content(),
        "first"
    );

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        assert_eq!(caption.set_text_content("second"), Ok(()));
    }
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("caption")
            .unwrap()
            .text_content(),
        "second"
    );
}

#[test]
fn a_write_is_immediately_visible_to_a_subsequent_read() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        assert_eq!(caption.set_text_content("new"), Ok(()));
        assert_eq!(
            caption.text_content(),
            "new",
            "direct DOM writes apply immediately, so a read behind them sees the updated text"
        );
    }
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("caption")
            .unwrap()
            .text_content(),
        "new"
    );
}

#[test]
fn a_handle_from_an_earlier_mount_is_refused_as_stale_not_as_unknown() {
    let (mut world, canvas) = world(CONTROLS);
    let live = element(&world, canvas, "caption");
    let stale = Entity::new(live.index(), live.generation().wrapping_add(1));

    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::dom::ops::text_content(&world, state, Entity::PLACEHOLDER),
            Err(UICommandError::UnknownElement),
            "an identity outside every mounted range names no element at all"
        );
        assert_eq!(
            acacia_ui_mount::dom::ops::text_content(&world, state, stale),
            Err(UICommandError::StaleGeneration),
            "an identity inside a live range but of an earlier mount names an \
             element that is gone, which is a different answer"
        );
    }

    assert_eq!(
        UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::dom::ops::set_text_content(world, state, stale, "after")
        }),
        Some(Err(UICommandError::StaleGeneration)),
        "a write to an element that is gone is refused as stale"
    );

    let doc = document_from_world(&mut world, canvas);
    assert!(doc.get_element(Entity::PLACEHOLDER).is_none());
    assert!(doc.get_element(stale).is_none());
}

#[test]
fn a_remount_makes_the_handles_it_replaced_stale() {
    let (mut world, canvas) = world(CONTROLS);
    let before = document_from_world(&mut world, canvas)
        .get_element_by_id("caption")
        .unwrap()
        .entity();

    let replacement = acacia_ui_mount::test_support::document(CONTROLS.replace("old", "fresh").as_str());
    assert!(
        UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(world, state, &replacement)
        })
        .expect("the canvas is mounted"),
        "the replacement document differs"
    );
    frame(&mut world);

    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        assert_eq!(
            acacia_ui_mount::dom::ops::text_content(&world, state, before),
            Err(UICommandError::StaleGeneration)
        );
    }
    let doc = document_from_world(&mut world, canvas);
    assert!(doc.get_element(before).is_none());
    let after = doc.get_element_by_id("caption").unwrap();
    assert_ne!(after.entity(), before, "a remount hands out fresh identities");
    assert_eq!(after.text_content(), "fresh");
}

#[test]
fn a_control_refuses_a_facet_it_does_not_have() {
    let (mut world, canvas) = world(CONTROLS);
    let doc = document_from_world(&mut world, canvas);
    let caption = doc.get_element_by_id("caption").unwrap();

    assert_eq!(
        caption.set_checked(true),
        Err(UICommandError::PropertyNotWritable),
        "a label is not a toggle, and writing checked is refused"
    );
    assert_eq!(
        element_number(&caption),
        Err(UICommandError::WrongValueKind),
        "a label is not a numeric control, and reading its number is refused"
    );
    assert_eq!(
        set_element_number(&caption, 1.0),
        Err(UICommandError::PropertyNotWritable)
    );
}

// -----------------------------------------------------------------------
// Selection
// -----------------------------------------------------------------------

#[test]
fn a_selected_index_is_written_and_read_back_through_the_document() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let menu = doc.get_element_by_id("menu").unwrap();
        assert_eq!(menu.set_selected_index(Some(2)), Ok(()));
        assert_eq!(menu.selected_index(), Some(2));
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let menu = doc.get_element_by_id("menu").unwrap();
        assert_eq!(menu.selected_index(), Some(2));
        assert_eq!(menu.set_selected_index(None), Ok(()));
        assert_eq!(
            menu.selected_index(),
            None,
            "clearing a selection is a selection of nothing, not a refusal"
        );
    }
    frame(&mut world);
    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("menu")
            .unwrap()
            .selected_index(),
        None
    );
}

#[test]
fn a_text_selected_key_round_trips_through_the_document() {
    let (mut world, canvas) = world(CONTROLS);
    let key = UICollectionKey::Text("green".into());

    {
        let doc = document_from_world(&mut world, canvas);
        let menu = doc.get_element_by_id("menu").unwrap();
        assert_eq!(menu.set_selected_key(Some(&key)), Ok(()));
        assert_eq!(menu.selected_key(), Some(key.clone()));
    }
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("menu")
            .unwrap()
            .selected_key(),
        Some(key)
    );
}

#[test]
fn selected_keys_round_trip_as_a_set() {
    let (mut world, canvas) = world(CONTROLS);
    let keys = [
        UICollectionKey::Text("red".into()),
        UICollectionKey::Integer(7),
        UICollectionKey::Text("blue".into()),
    ];

    {
        let doc = document_from_world(&mut world, canvas);
        let tags = doc.get_element_by_id("tags").unwrap();
        assert_eq!(tags.set_selected_keys(&keys), Ok(()));
        assert_eq!(tags.selected_keys(), keys);
    }
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("tags")
            .unwrap()
            .selected_keys(),
        keys
    );
}

#[test]
fn a_single_selection_element_refuses_a_multiple_selection_write() {
    let (mut world, canvas) = world(CONTROLS);
    let doc = document_from_world(&mut world, canvas);
    let menu = doc.get_element_by_id("menu").unwrap();
    let keys = [UICollectionKey::Integer(1), UICollectionKey::Integer(2)];

    assert_eq!(
        menu.set_selected_keys(&keys),
        Err(UICommandError::PropertyNotWritable),
        "what an element can select is what it declared, and the DOM does not widen it"
    );
}

// -----------------------------------------------------------------------
// Custom states
// -----------------------------------------------------------------------

#[test]
fn a_custom_state_is_set_and_read_back_by_name() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        assert!(doc.resolve_state("busy").is_some());
        assert!(doc.resolve_state("   ").is_none());
        let go = doc.get_element_by_id("go").unwrap();
        assert_eq!(go.set_state("busy", true), Ok(()));
        assert!(go.get_state("busy"));
        assert!(
            !go.get_state("idle"),
            "a state nobody set is off rather than absent"
        );
    }
    frame(&mut world);

    {
        let doc = document_from_world(&mut world, canvas);
        let go = doc.get_element_by_id("go").unwrap();
        assert!(go.get_state("busy"));
        assert_eq!(go.set_state("busy", false), Ok(()));
        assert!(!go.get_state("busy"));
    }
    frame(&mut world);

    assert!(
        !document_from_world(&mut world, canvas)
            .get_element_by_id("go")
            .unwrap()
            .get_state("busy")
    );
}

// -----------------------------------------------------------------------
// Bindings
// -----------------------------------------------------------------------

#[test]
fn a_binding_reads_back_what_the_frame_committed_into_it() {
    let (mut world, canvas) = world(BOUND);
    let score = UIBindingId::from_name("score");

    {
        let doc = document_from_world(&mut world, canvas);
        assert_eq!(doc.set_binding(score, UIValue::Text("9".into())), Ok(()));
        assert_eq!(doc.get_binding(score), Ok(Some(UIValue::Text("9".into()))));
        assert_eq!(
            doc.get_element_by_id("score").unwrap().text_content(),
            "9",
            "writing the slot drove the element that bound it"
        );
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(doc.get_binding(score), Ok(Some(UIValue::Text("9".into()))));
    assert_eq!(doc.get_element_by_id("score").unwrap().text_content(), "9");
}

#[test]
fn a_binding_no_document_declares_is_refused() {
    let (mut world, canvas) = world(BOUND);
    let doc = document_from_world(&mut world, canvas);

    assert_eq!(
        doc.get_binding(UIBindingId::from_name("nothing-declares-this")),
        Err(UICommandError::UnknownBinding)
    );
}

#[test]
fn a_rejected_batch_refuses_and_applies_nothing() {
    let (mut world, canvas) = world(BOUND);

    {
        let doc = document_from_world(&mut world, canvas);
        // The first update is well typed and the second mismatches the boolean
        // slot kind: the whole transaction is rejected atomically.
        let mismatched = [
            UIBindingWrite::new("score", "42"),
            UIBindingWrite::new("muted", 1.0_f64),
        ];
        assert_eq!(
            doc.apply_bindings(&mismatched),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            doc.get_element_by_id("score").unwrap().text_content(),
            "0",
            "the well-typed half of a rejected transaction is not applied either"
        );

        // An unwritable value variant is refused before committing anything.
        let invalid_kind = [
            UIBindingWrite::new("score", "42"),
            UIBindingWrite {
                binding: UIBindingId::from_name("muted"),
                value: UIValue::Color(acacia_core::Color::RED),
            },
        ];
        assert_eq!(
            doc.apply_bindings(&invalid_kind),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(doc.get_element_by_id("score").unwrap().text_content(), "0");
    }
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("score")
            .unwrap()
            .text_content(),
        "0"
    );
}

#[test]
fn an_accepted_batch_applies_every_update_together() {
    let (mut world, canvas) = world(BOUND);

    {
        let doc = document_from_world(&mut world, canvas);
        let updates = [
            UIBindingWrite::new("score", "42"),
            UIBindingWrite::new("muted", true),
        ];
        assert_eq!(doc.apply_bindings(&updates), Ok(()));
        assert_eq!(doc.get_element_by_id("score").unwrap().text_content(), "42");
        assert!(doc.get_element_by_id("mute").unwrap().checked());
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(doc.get_element_by_id("score").unwrap().text_content(), "42");
    assert!(doc.get_element_by_id("mute").unwrap().checked());
}
