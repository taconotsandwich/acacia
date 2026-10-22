// -----------------------------------------------------------------------
// The states a running interface is in, as the mounted tree answers them
// -----------------------------------------------------------------------
//
// A presentation state is a question about the document as it is right now, so
// each of these drives the runtime into the state and reads back the style the
// rules gave it. The invalidation is half the point: a state that changes
// without a restyle is a rule that stopped being true and kept painting.

/// The red every fixture starts in, so a rule that did not apply is visible.
fn is_red(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.r > 0.99 && style.color.g < 0.01
}

/// The green every state rule paints.
fn is_green(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.g > 0.5 && style.color.r < 0.01
}

#[test]
fn a_placeholder_shown_rule_lasts_exactly_as_long_as_the_hint_does() {
    let mut state = resolved(
        r#"<html><head><style>
#f { color: #ff0000; }
#f:placeholder-shown { color: #00ff00; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#,
    );
    let field = state.dom().query_selector("#f").expect("field");
    assert!(
        is_green(state.style(field)),
        "an empty field shows its hint"
    );

    assert_eq!(state.write_text_at(field, "typed"), Ok(true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_red(state.style(field)),
        "a field holding text shows no hint"
    );

    assert_eq!(state.write_text_at(field, ""), Ok(true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_green(state.style(field)),
        "emptying the field brings the hint back"
    );
}

#[test]
fn an_indeterminate_control_is_neither_checked_nor_unchecked() {
    let mut state = resolved(
        r#"<html><head><style>
#t { color: #ff0000; }
#t:indeterminate { color: #00ff00; }
#t:checked { color: #0000ff; }
</style></head><body><toggle id="t" checked="mixed"></toggle></body></html>"#,
    );
    let toggle = state.dom().query_selector("#t").expect("toggle");
    assert!(
        is_green(state.style(toggle)),
        "a control standing for several others is in the third state"
    );
    assert!(
        !state.is_checked(toggle),
        "the third state is not a checked one"
    );

    assert!(state.set_value_at(toggle, "checked", "true"));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(
        state.style(toggle).color.b > 0.99,
        "settling the control restyles it as checked"
    );
}

#[test]
fn a_selected_rule_follows_the_selection_the_parent_holds() {
    let mut state = resolved(
        r#"<html><head><style>
.row { color: #ff0000; }
.row:selected { color: #00ff00; }
</style></head><body><div id="list"><div id="a" class="row" value="a"></div>
<div id="b" class="row" value="b"></div></div></body></html>"#,
    );
    let list = state.dom().query_selector("#list").expect("list");
    let first = state.dom().query_selector("#a").expect("first row");
    let second = state.dom().query_selector("#b").expect("second row");
    assert!(is_red(state.style(first)) && is_red(state.style(second)));

    // A selection written as a position names the second element child.
    assert!(state.set_selection_at(
        list,
        crate::mounted::MountedSelection {
            index: Some(1),
            keys: Vec::new(),
        }
    ));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(is_red(state.style(first)));
    assert!(is_green(state.style(second)));

    // The same selection written as a key names the child whose value it is.
    assert!(state.set_selection_at(
        list,
        crate::mounted::MountedSelection {
            index: None,
            keys: vec![crate::mounted::UiSelectionKey::Text("a".to_owned())],
        }
    ));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_green(state.style(first)) && is_red(state.style(second)),
        "the selection moved, so both rows restyled"
    );
}

#[test]
fn focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing() {
    // The advertised rule is written after the plain one and weighs the same,
    // so whichever colour shows says which of the two states the control is in.
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 80px; height: 24px; color: #ff0000; }
#s { width: 80px; height: 24px; color: #ff0000; }
#f:focus { color: #0000ff; }
#s:focus { color: #0000ff; }
#f:focus-visible { color: #00ff00; }
#s:focus-visible { color: #00ff00; }
</style></head><body><input id="f"></input><slider id="s"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let field = node_index(&world, entity, "#f");
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert!(
        is_green(canvas(&world, entity).style(field)),
        "a control that takes typing advertises its focus however it arrived"
    );

    pointer_frame(&mut world, [100.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);
    let styles = canvas(&world, entity);
    assert!(
        styles.style(slider).color.b > 0.99,
        "a control the pointer focused holds the focus without advertising it"
    );
    assert!(
        is_red(styles.style(field)),
        "the control that lost the focus stopped advertising it"
    );
}

#[test]
fn focus_within_is_answered_by_every_element_the_focus_is_inside() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#wrap { width: 100px; height: 24px; color: #ff0000; }
#f { width: 80px; height: 24px; }
#away { width: 60px; height: 24px; }
#wrap:focus-within { color: #00ff00; }
</style></head><body><div id="wrap"><input id="f"></input></div><div id="away" tab-index="-1"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let wrap = node_index(&world, entity, "#wrap");
    assert!(is_red(canvas(&world, entity).style(wrap)));

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert!(
        is_green(canvas(&world, entity).style(wrap)),
        "the focus is inside the wrapper"
    );

    // A press moves focus only to what takes it, as in Slint.
    pointer_frame(&mut world, [130.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [130.0, 12.0], &[]);
    assert!(
        is_red(canvas(&world, entity).style(wrap)),
        "focus left the wrapper, so the wrapper restyled"
    );
}
