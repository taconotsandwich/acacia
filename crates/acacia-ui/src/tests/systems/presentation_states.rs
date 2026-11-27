// -----------------------------------------------------------------------
// The states a running interface is in, as the mounted tree answers them
// -----------------------------------------------------------------------
//
// A presentation state is a question about the document as it is right now, so
// each of these drives the runtime into the state and reads back the style the
// rules gave it. The invalidation is half the point: a state that changes
// without a restyle is a rule that stopped being true and kept painting.

/// The red every fixture starts in, so a rule that did not apply is visible.
pub(super) fn is_red(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.r > 0.99 && style.color.g < 0.01
}

/// The green every state rule paints.
pub(super) fn is_green(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.g > 0.5 && style.color.r < 0.01
}

#[test]
pub(super) fn a_placeholder_shown_rule_lasts_exactly_as_long_as_the_hint_does() {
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
pub(super) fn an_indeterminate_control_is_neither_checked_nor_unchecked() {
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
pub(super) fn a_selected_rule_follows_the_selection_the_parent_holds() {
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
