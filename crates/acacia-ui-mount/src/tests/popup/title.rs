const TITLE_HTML: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
#save::-acacia-tooltip { color: #ff0000; }
</style></head><body>
<button id="save" title="Save the scene">Save</button>
<button id="blank" title="  ">Blank</button>
<div id="last"></div>
</body></html>"##;

#[test]
fn a_title_owns_one_hint_popover_styled_as_its_tooltip_pseudo_element() {
    let (mut world, canvas) = navigation_world(TITLE_HTML);
    let mut state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let save = state.find_authored_node("save").expect("save");
    let blank = state.find_authored_node("blank").expect("blank");
    let hint = state.tooltip_node(save).expect("a title owns a hint");

    assert_eq!(state.tooltip_node(blank), None, "a blank title says nothing");
    assert_eq!(state.tooltip_node(hint), None, "a hint has no hint of its own");
    assert_eq!(authored::tag(state.view(), hint), Some(UIPopupTag::Tooltip));
    assert_eq!(state.view().text(hint), Some("Save the scene"));
    assert_eq!(state.view().parent(hint), Some(state.root()));
    assert_eq!(authored::anchor(&state, hint), Some(UIPopupAnchor::Element(save)));
    assert_eq!(
        authored::placement(state.view(), hint).side,
        acacia_ui_api::UIPopupSide::Top
    );
    let style = state.view().style(hint);
    assert!((style.color.r - 1.0).abs() < 1e-4, "the owner's ::-acacia-tooltip rule");
    assert_eq!(style.pointer_events, acacia_ui_style::PointerEvents::None);

    // The root is `html`: `body` is the last child it was written with, and
    // the hint hangs after it.
    let root = state.root();
    let last = state.find_authored_node("last").expect("last");
    let body = state.view().parent(last).expect("body");
    assert_eq!(state.view().parent(body), Some(root));
    let selector = format!("{} > :last-child", state.view().node(root).tag);
    assert_eq!(
        state.find_all_selector(&selector),
        Some(vec![body]),
        "no selector counts the hint among the root's children"
    );

    assert!(state.live_node_mut(save).unwrap().set_value("title", "Store the scene"));
    assert_eq!(state.view().text(hint), Some("Store the scene"));
    assert_eq!(state.tooltip_node(save), Some(hint), "one hint per element");

    assert!(state.live_node_mut(save).unwrap().set_value("title", ""));
    assert!(!state.view().is_visible(hint), "an emptied title hides the hint");

    assert!(state.live_node_mut(blank).unwrap().set_value("title", "Now it speaks"));
    let late = state.tooltip_node(blank).expect("a title written later owns a hint");
    assert_eq!(state.view().text(late), Some("Now it speaks"));
}
