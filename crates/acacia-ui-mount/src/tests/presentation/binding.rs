// -----------------------------------------------------------------------
// Binding slots: one name, one kind, one transaction
// -----------------------------------------------------------------------

/// A document that binds one slot of every kind the compiler types, with one
/// name bound by two elements and one element bound through two names.
fn bound_state() -> (World, MountedUIInstance) {
    mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<label id="score" acacia-bind-text="score">0</label>"#,
        r#"<label id="mirror" acacia-bind-text="score">0</label>"#,
        r#"<input id="mute" type="checkbox" acacia-bind-checked="muted" acacia-bind-disabled="!ready">"#,
        r#"<input id="volume" type="range" min="0" max="10" value="4" acacia-bind-value="level">"#,
        r#"<div id="panel" acacia-bind-hidden="!shown" acacia-bind-class="tone"></div>"#,
        r#"<acacia-list-view id="menu" aria-multiselectable="false" "#,
        r#"acacia-bind-selected-index="choice"></acacia-list-view>"#,
        r#"<img id="hero" acacia-bind-src="picture">"#,
        r#"<input id="who" acacia-bind-value="name">"#,
        r#"<div id="keyed" acacia-bind-key-claims="claims"></div>"#,
        r#"</body></html>"#,
    ))
}

/// The identity of an authored binding name.
fn binding(name: &str) -> UIBindingId {
    UIBindingId::from_name(name)
}

/// Write one value into the slot `name` names.
fn write(
    world: &mut World,
    state: &mut MountedUIInstance,
    name: &str,
    value: UIBindingValue,
) -> Result<bool, UICommandError> {
    set_presentation_binding(world, state, binding(name), value)
}

/// What the slot `name` names holds.
fn read(state: &MountedUIInstance, name: &str) -> Option<UIBindingValue> {
    presentation_binding(state, binding(name)).expect("the document declares this slot")
}

/// The classes an element matches with, as the strings they are compared to.
fn classes(world: &World, state: &MountedUIInstance, element: Entity) -> Vec<String> {
    state.classes_at(world, element)
}

/// One staged update.
fn update(name: &str, value: UIBindingValue) -> UIBindingWrite {
    UIBindingWrite {
        binding: binding(name),
        value,
    }
}

#[test]
fn one_write_drives_every_element_that_bound_the_name() {
    let (mut world, mut state) = bound_state();
    let score = node(&world, &state, "score");
    let mirror = node(&world, &state, "mirror");

    assert_eq!(
        write(&mut world, &mut state, "score", UIBindingValue::text("9".to_owned())),
        Ok(true)
    );

    assert_eq!(state.direct_text_content(&world, score).as_deref(), Some("9"));
    assert_eq!(
        state.direct_text_content(&world, mirror).as_deref(),
        Some("9"),
        "the name is the slot, and both labels bound it"
    );
    assert_eq!(
        read(&state, "score"),
        Some(UIBindingValue::text("9".into()))
    );
    let authored_doc = state.ui_document();
    let doc_score = world.get::<UIElement>(score).unwrap().node_id.unwrap();
    let score_text = authored_doc
        .text_slot(doc_score)
        .and_then(|slot| slot.text)
        .and_then(|id| authored_doc.text(id));
    assert_eq!(score_text, Some("0"), "the authored document is never rewritten");
}

#[test]
fn every_typed_target_drives_the_facet_it_was_compiled_for() {
    let (mut world, mut state) = bound_state();
    let picture = AssetId::from_uuid(uuid::Uuid::from_u128(0x5eed));

    assert_eq!(
        write(&mut world, &mut state, "muted", UIBindingValue::boolean(true)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "level", UIBindingValue::number(7.0)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "shown", UIBindingValue::boolean(true)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "shown", UIBindingValue::boolean(false)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "choice", UIBindingValue::integer(2)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "picture", UIBindingValue::asset(picture)),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "name", UIBindingValue::text("ada".to_owned())),
        Ok(true)
    );
    assert_eq!(
        write(&mut world, &mut state, "ready", UIBindingValue::boolean(false)),
        Ok(true)
    );

    assert!(state.is_checked(&world, node(&world, &state, "mute")));
    assert_eq!(
        presentation_enabled(&world, &state, handle(&world, &state, "mute")),
        Ok(false),
        "one element carries two slots, and each drives its own facet"
    );
    assert_eq!(
        presentation_number(&world, &state, handle(&world, &state, "volume")),
        Ok(7.0)
    );
    assert!(state.is_hidden_at(&world, node(&world, &state, "panel")));
    assert_eq!(state.selection_at(&world, node(&world, &state, "menu")).index, Some(2));
    let source = picture.to_string();
    assert_eq!(
        state
            .value_at(&world, node(&world, &state, "hero"), "src")
            .as_deref(),
        Some(source.as_str()),
        "an image slot names the asset the element shows"
    );
    assert_eq!(
        state
            .direct_text_content(&world, node(&world, &state, "who"))
            .as_deref(),
        Some("ada"),
        "a text input's value is the text it holds"
    );
}

#[test]
fn a_write_is_refused_with_the_reason_it_was_refused() {
    let (mut world, mut state) = bound_state();

    assert_eq!(
        write(&mut world, &mut state, "nothing", UIBindingValue::text("x".to_owned())),
        Err(UICommandError::UnknownBinding),
        "a name no element bound reaches no slot"
    );
    assert_eq!(
        write(&mut world, &mut state, "score", UIBindingValue::integer(1)),
        Err(UICommandError::WrongValueKind),
        "the slot carries text, and nothing converts into it"
    );
    assert_eq!(
        write(&mut world, &mut state, "level", UIBindingValue::number(f64::NAN)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        write(&mut world, &mut state, "choice", UIBindingValue::integer(-1)),
        Err(UICommandError::WrongValueKind),
        "a position before the first record is no position"
    );
    assert_eq!(
        write(
            &mut world,
            &mut state,
            "score",
            UIBindingValue::Value(acacia_value::Value::Color(acacia_core::Color::WHITE)),
        ),
        Err(UICommandError::WrongValueKind),
        "a canonical value shape outside binding slots is refused"
    );
    assert_eq!(
        read(&state, "score"),
        None,
        "a refused write commits nothing"
    );
}

#[test]
fn a_batch_lands_whole_or_changes_nothing() {
    let (mut world, mut state) = bound_state();
    let score = node(&world, &state, "score");
    state.refresh_semantics(&mut world);

    assert_eq!(
        apply_presentation_bindings(
            &mut world,
            &mut state,
            &[
                update("score", UIBindingValue::text("9".to_owned())),
                update("level", UIBindingValue::number(f64::INFINITY)),
            ],
        ),
        Err(UICommandError::WrongValueKind),
        "a batch is refused as a whole, for the reason of the update that cannot be applied"
    );
    assert_eq!(
        apply_presentation_bindings(
            &mut world,
            &mut state,
            &[
                update("score", UIBindingValue::text("9".to_owned())),
                update("nothing", UIBindingValue::text("9".to_owned())),
            ],
        ),
        Err(UICommandError::UnknownBinding)
    );

    assert_eq!(read(&state, "score"), None);
    assert_eq!(state.direct_text_content(&world, score).as_deref(), Some("0"));
    assert_eq!(
        presentation_number(&world, &state, handle(&world, &state, "volume")),
        Ok(4.0)
    );
    assert!(
        !state.any_dirty(&world, DirtyFlags::SEMANTICS_DIRTY),
        "a rejected batch damages nothing, so nothing is published"
    );

    assert_eq!(
        apply_presentation_bindings(
            &mut world,
            &mut state,
            &[
                update("score", UIBindingValue::text("9".to_owned())),
                update("level", UIBindingValue::number(7.0)),
            ],
        ),
        Ok(true)
    );
    assert_eq!(state.direct_text_content(&world, score).as_deref(), Some("9"));
    assert_eq!(
        presentation_number(&world, &state, handle(&world, &state, "volume")),
        Ok(7.0)
    );
    assert!(state.any_dirty(&world, DirtyFlags::SEMANTICS_DIRTY));
}

#[test]
fn a_batch_commits_the_last_value_written_to_one_slot() {
    let (mut world, mut state) = bound_state();
    let panel = node(&world, &state, "panel");

    assert_eq!(
        apply_presentation_bindings(
            &mut world,
            &mut state,
            &[
                update("tone", UIBindingValue::text("warm".to_owned())),
                update("tone", UIBindingValue::text("cold".to_owned())),
            ],
        ),
        Ok(true)
    );

    assert_eq!(classes(&world, &state, panel), ["cold"]);
    assert_eq!(
        read(&state, "tone"),
        Some(UIBindingValue::text("cold".into()))
    );

    assert_eq!(
        write(&mut world, &mut state, "tone", UIBindingValue::text("warm".to_owned())),
        Ok(true)
    );
    assert_eq!(
        classes(&world, &state, panel),
        ["warm"],
        "the class a slot put on is the one it takes off again"
    );
}

#[test]
fn committing_what_a_slot_already_holds_damages_nothing() {
    let (mut world, mut state) = bound_state();
    let updates = [
        update("score", UIBindingValue::text("9".to_owned())),
        update("muted", UIBindingValue::boolean(true)),
    ];

    assert_eq!(
        apply_presentation_bindings(&mut world, &mut state, &updates),
        Ok(true)
    );
    state.refresh_semantics(&mut world);

    assert_eq!(
        apply_presentation_bindings(&mut world, &mut state, &updates),
        Ok(false),
        "every element already holds what the batch says"
    );
    assert!(!state.any_dirty(&world, DirtyFlags::SEMANTICS_DIRTY));
    assert_eq!(read(&state, "muted"), Some(UIBindingValue::boolean(true)));
}

#[test]
fn driving_key_claims_writes_the_acacia_key_claims_attribute() {
    let (mut world, mut state) = bound_state();
    let keyed = node(&world, &state, "keyed");
    assert_eq!(
        write(
            &mut world,
            &mut state,
            "claims",
            UIBindingValue::text("Tab ArrowLeft".into()),
        ),
        Ok(true)
    );
    let views = crate::ecs_dom::UIWorldViews::new(&world);
    assert_eq!(
        views.tree(&state).value(keyed, "acacia-key-claims"),
        Some("Tab ArrowLeft")
    );
}

#[test]
fn bound_class_splits_whitespace_tokens_and_diffs_updates() {
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<div id="frame" class="base" acacia-bind-class="state"></div>"#,
        r#"</body></html>"#,
    ));
    let frame = node(&world, &state, "frame");

    assert_eq!(
        write(
            &mut world,
            &mut state,
            "state",
            UIBindingValue::text("fitted cursor-crosshair".into()),
        ),
        Ok(true)
    );
    assert_eq!(
        classes(&world, &state, frame),
        ["base", "fitted", "cursor-crosshair"]
    );

    assert_eq!(
        write(
            &mut world,
            &mut state,
            "state",
            UIBindingValue::text("fitted cursor-crosshair".into()),
        ),
        Ok(false)
    );

    assert_eq!(
        write(
            &mut world,
            &mut state,
            "state",
            UIBindingValue::text("fitted cursor-pointer".into()),
        ),
        Ok(true)
    );
    assert_eq!(
        classes(&world, &state, frame),
        ["base", "fitted", "cursor-pointer"]
    );

    assert_eq!(
        write(&mut world, &mut state, "state", UIBindingValue::text(String::new())),
        Ok(true)
    );
    assert_eq!(classes(&world, &state, frame), ["base"]);
}

#[test]
fn a_bound_write_to_the_focused_field_is_its_committed_value() {
    fn focus_on(
        world: &mut World,
        state: &mut MountedUIInstance,
        queue: &mut acacia_events::EngineEventQueue,
        target: Entity,
    ) {
        let mut sink = crate::action_events::UIActionSink::new(queue);
        assert_eq!(
            try_presentation_focus(world, state, Some(&mut sink), focus_canvas(), target),
            Ok(true)
        );
    }
    fn changes(queue: &acacia_events::EngineEventQueue) -> usize {
        published(queue)
            .into_iter()
            .filter(|&what| what == (UIEventId::Change, UIEventPhase::End))
            .count()
    }
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input id="who" acacia-bind-value="name">"#,
        r#"<input id="count" type="number" min="0" max="100" value="5" acacia-bind-value="quantity">"#,
        r#"<button id="away">Away</button>"#,
        r#"</body></html>"#,
    ));
    let away = handle(&world, &state, "away");
    for (field, name, value) in [
        ("who", "name", UIBindingValue::text("ada".to_owned())),
        ("count", "quantity", UIBindingValue::number(7.0)),
    ] {
        let mut queue = acacia_events::EngineEventQueue::new();
        let control = handle(&world, &state, field);
        focus_on(&mut world, &mut state, &mut queue, control);
        assert_eq!(write(&mut world, &mut state, name, value), Ok(true));
        focus_on(&mut world, &mut state, &mut queue, away);
        assert_eq!(
            changes(&queue),
            0,
            "{field}: what a binding wrote is no change when focus leaves"
        );
    }

    // An edit of its own after the binding wrote is what leaving reports.
    let mut queue = acacia_events::EngineEventQueue::new();
    let who = node(&world, &state, "who");
    let who_handle = handle(&world, &state, "who");
    focus_on(&mut world, &mut state, &mut queue, who_handle);
    crate::systems::controls::field_edit::edit(
        &mut world,
        &mut state,
        who,
        acacia_text::TextFieldOp::Commit("!"),
    );
    focus_on(&mut world, &mut state, &mut queue, away);
    assert_eq!(changes(&queue), 1);
}
