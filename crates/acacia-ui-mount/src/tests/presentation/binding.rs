// -----------------------------------------------------------------------
// Binding slots: one name, one kind, one transaction
// -----------------------------------------------------------------------

/// A document that binds one slot of every kind the compiler types, with one
/// name bound by two elements and one element bound through two names.
fn bound_state() -> MountedUiInstance {
    mounted(concat!(
        r#"<html><body>"#,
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
fn binding(name: &str) -> UiBindingId {
    UiBindingId::from_name(name)
}

/// Write one value into the slot `name` names.
fn write(
    state: &mut MountedUiInstance,
    name: &str,
    value: UiBindingValue,
) -> Result<bool, UiCommandError> {
    set_presentation_binding(state, binding(name), value)
}

/// What the slot `name` names holds.
fn read(state: &MountedUiInstance, name: &str) -> Option<UiBindingValue> {
    presentation_binding(state, binding(name)).expect("the document declares this slot")
}

/// The classes an element matches with, as the strings they are compared to.
fn classes(state: &MountedUiInstance, element: u32) -> Vec<&str> {
    state
        .classes_at(element)
        .iter()
        .map(String::as_str)
        .collect()
}

/// One staged update.
fn update(name: &str, value: UiBindingValue) -> UiBindingWrite {
    UiBindingWrite {
        binding: binding(name),
        value,
    }
}

#[test]
fn one_write_drives_every_element_that_bound_the_name() {
    let mut state = bound_state();
    let score = node(&state, "score");
    let mirror = node(&state, "mirror");

    assert_eq!(
        write(&mut state, "score", UiBindingValue::text("9".to_owned())),
        Ok(true)
    );

    assert_eq!(state.direct_text_content(score).as_deref(), Some("9"));
    assert_eq!(
        state.direct_text_content(mirror).as_deref(),
        Some("9"),
        "the name is the slot, and both labels bound it"
    );
    assert_eq!(
        read(&state, "score"),
        Some(UiBindingValue::text("9".into()))
    );
    assert_eq!(
        state.dom().direct_text_content(score).as_deref(),
        Some("0"),
        "the authored document is never rewritten"
    );
}

#[test]
fn every_typed_target_drives_the_facet_it_was_compiled_for() {
    let mut state = bound_state();
    let picture = AssetId::from_uuid(uuid::Uuid::from_u128(0x5eed));

    assert_eq!(
        write(&mut state, "muted", UiBindingValue::boolean(true)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "level", UiBindingValue::number(7.0)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "shown", UiBindingValue::boolean(true)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "shown", UiBindingValue::boolean(false)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "choice", UiBindingValue::integer(2)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "picture", UiBindingValue::asset(picture)),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "name", UiBindingValue::text("ada".to_owned())),
        Ok(true)
    );
    assert_eq!(
        write(&mut state, "ready", UiBindingValue::boolean(false)),
        Ok(true)
    );

    assert!(state.is_checked(node(&state, "mute")));
    assert_eq!(
        presentation_enabled(&state, handle(&state, "mute")),
        Ok(false),
        "one element carries two slots, and each drives its own facet"
    );
    assert_eq!(
        presentation_number(&state, handle(&state, "volume")),
        Ok(7.0)
    );
    assert!(!state.is_visible_at(node(&state, "panel")));
    assert_eq!(state.selection_at(node(&state, "menu")).index, Some(2));
    let source = picture.to_string();
    assert_eq!(
        state.value_at(node(&state, "hero"), "src"),
        Some(source.as_str()),
        "an image slot names the asset the element shows"
    );
    assert_eq!(
        state.direct_text_content(node(&state, "who")).as_deref(),
        Some("ada"),
        "a text input's value is the text it holds"
    );
}

#[test]
fn a_write_is_refused_with_the_reason_it_was_refused() {
    let mut state = bound_state();

    assert_eq!(
        write(&mut state, "nothing", UiBindingValue::text("x".to_owned())),
        Err(UiCommandError::UnknownElement),
        "a name no element bound reaches no slot"
    );
    assert_eq!(
        write(&mut state, "score", UiBindingValue::integer(1)),
        Err(UiCommandError::WrongValueKind),
        "the slot carries text, and nothing converts into it"
    );
    assert_eq!(
        write(&mut state, "level", UiBindingValue::number(f64::NAN)),
        Err(UiCommandError::WrongValueKind)
    );
    assert_eq!(
        write(&mut state, "choice", UiBindingValue::integer(-1)),
        Err(UiCommandError::WrongValueKind),
        "a position before the first record is no position"
    );
    assert_eq!(
        write(
            &mut state,
            "score",
            UiBindingValue::Value(acacia_value::Value::Color(acacia_core::Color::WHITE)),
        ),
        Err(UiCommandError::WrongValueKind),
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
    let mut state = bound_state();
    let score = node(&state, "score");
    state.refresh_semantics();

    assert_eq!(
        apply_presentation_bindings(
            &mut state,
            &[
                update("score", UiBindingValue::text("9".to_owned())),
                update("level", UiBindingValue::number(f64::INFINITY)),
            ],
        ),
        Err(UiCommandError::TransactionRejected),
        "a batch is refused as a whole, whichever update cannot be applied"
    );

    assert_eq!(read(&state, "score"), None);
    assert_eq!(state.direct_text_content(score).as_deref(), Some("0"));
    assert_eq!(
        presentation_number(&state, handle(&state, "volume")),
        Ok(4.0)
    );
    assert!(
        !state.any_dirty(DirtyFlags::SEMANTICS_DIRTY),
        "a rejected batch damages nothing, so nothing is published"
    );

    assert_eq!(
        apply_presentation_bindings(
            &mut state,
            &[
                update("score", UiBindingValue::text("9".to_owned())),
                update("level", UiBindingValue::number(7.0)),
            ],
        ),
        Ok(true)
    );
    assert_eq!(state.direct_text_content(score).as_deref(), Some("9"));
    assert_eq!(
        presentation_number(&state, handle(&state, "volume")),
        Ok(7.0)
    );
    assert!(state.any_dirty(DirtyFlags::SEMANTICS_DIRTY));
}

#[test]
fn a_batch_commits_the_last_value_written_to_one_slot() {
    let mut state = bound_state();
    let panel = node(&state, "panel");

    assert_eq!(
        apply_presentation_bindings(
            &mut state,
            &[
                update("tone", UiBindingValue::text("warm".to_owned())),
                update("tone", UiBindingValue::text("cold".to_owned())),
            ],
        ),
        Ok(true)
    );

    assert_eq!(classes(&state, panel), ["cold"]);
    assert_eq!(
        read(&state, "tone"),
        Some(UiBindingValue::text("cold".into()))
    );

    assert_eq!(
        write(&mut state, "tone", UiBindingValue::text("warm".to_owned())),
        Ok(true)
    );
    assert_eq!(
        classes(&state, panel),
        ["warm"],
        "the class a slot put on is the one it takes off again"
    );
}

#[test]
fn committing_what_a_slot_already_holds_damages_nothing() {
    let mut state = bound_state();
    let updates = [
        update("score", UiBindingValue::text("9".to_owned())),
        update("muted", UiBindingValue::boolean(true)),
    ];

    assert_eq!(apply_presentation_bindings(&mut state, &updates), Ok(true));
    state.refresh_semantics();

    assert_eq!(
        apply_presentation_bindings(&mut state, &updates),
        Ok(false),
        "every element already holds what the batch says"
    );
    assert!(!state.any_dirty(DirtyFlags::SEMANTICS_DIRTY));
    assert_eq!(read(&state, "muted"), Some(UiBindingValue::boolean(true)));
}

#[test]
fn driving_key_claims_writes_the_acacia_key_claims_attribute() {
    let mut state = bound_state();
    let keyed = node(&state, "keyed");
    assert_eq!(write(&mut state, "claims", UiBindingValue::text("Tab ArrowLeft".into())), Ok(true));
    assert_eq!(state.view().value(keyed, "acacia-key-claims"), Some("Tab ArrowLeft"));
}

#[test]
fn bound_class_splits_whitespace_tokens_and_diffs_updates() {
    let mut state = mounted(concat!(
        r#"<html><body>"#,
        r#"<div id="frame" class="base" acacia-bind-class="state"></div>"#,
        r#"</body></html>"#,
    ));
    let frame = node(&state, "frame");

    assert_eq!(
        write(&mut state, "state", UiBindingValue::text("fitted cursor-crosshair".into())),
        Ok(true)
    );
    assert_eq!(classes(&state, frame), ["base", "fitted", "cursor-crosshair"]);

    assert_eq!(
        write(&mut state, "state", UiBindingValue::text("fitted cursor-crosshair".into())),
        Ok(false)
    );

    assert_eq!(
        write(&mut state, "state", UiBindingValue::text("fitted cursor-pointer".into())),
        Ok(true)
    );
    assert_eq!(classes(&state, frame), ["base", "fitted", "cursor-pointer"]);

    assert_eq!(
        write(&mut state, "state", UiBindingValue::text(String::new())),
        Ok(true)
    );
    assert_eq!(classes(&state, frame), ["base"]);
}

#[test]
fn a_bound_write_to_the_focused_field_is_its_committed_value() {
    fn focus_on(
        state: &mut MountedUiInstance,
        queue: &mut acacia_events::EngineEventQueue,
        target: UiElementId,
    ) {
        let mut sink = crate::action_events::UiActionSink::new(queue);
        assert_eq!(
            try_presentation_focus(state, Some(&mut sink), focus_canvas(), target),
            Ok(true)
        );
    }
    fn changes(queue: &acacia_events::EngineEventQueue) -> usize {
        published(queue)
            .into_iter()
            .filter(|&what| what == (UiEventId::Change, UiEventPhase::End))
            .count()
    }
    let mut state = mounted(concat!(
        r#"<html><body>"#,
        r#"<input id="who" acacia-bind-value="name">"#,
        r#"<input id="count" type="number" min="0" max="100" value="5" acacia-bind-value="quantity">"#,
        r#"<button id="away">Away</button>"#,
        r#"</body></html>"#,
    ));
    let away = handle(&state, "away");
    for (field, name, value) in [
        ("who", "name", UiBindingValue::text("ada".to_owned())),
        ("count", "quantity", UiBindingValue::number(7.0)),
    ] {
        let mut queue = acacia_events::EngineEventQueue::new();
        let control = handle(&state, field);
        focus_on(&mut state, &mut queue, control);
        assert_eq!(write(&mut state, name, value), Ok(true));
        focus_on(&mut state, &mut queue, away);
        assert_eq!(
            changes(&queue),
            0,
            "{field}: what a binding wrote is no change when focus leaves"
        );
    }

    // An edit of its own after the binding wrote is what leaving reports.
    let mut queue = acacia_events::EngineEventQueue::new();
    let who = node(&state, "who");
    let who_handle = handle(&state, "who");
    focus_on(&mut state, &mut queue, who_handle);
    crate::systems::controls::field_edit::edit(
        &mut state,
        who,
        acacia_ui_text::TextFieldOp::Commit("!"),
    );
    focus_on(&mut state, &mut queue, away);
    assert_eq!(changes(&queue), 1);
}
