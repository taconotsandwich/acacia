const TITLE_HTML: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
</style></head><body>
<button id="save" title="Save the scene">Save</button>
<button id="blank" title="  ">Blank</button>
<div id="last"></div>
</body></html>"##;

#[test]
fn a_title_owns_one_hint_popover_styled_as_its_tooltip_pseudo_element() {
    let (mut world, canvas) = navigation_world(TITLE_HTML);
    let mut state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let save = state.find_authored_node(&world, "save").expect("save");
    let blank = state.find_authored_node(&world, "blank").expect("blank");
    let hint = state.tooltip_node(&world, save).expect("a title owns a hint");

    assert_eq!(state.tooltip_node(&world, blank), None, "a blank title says nothing");
    assert_eq!(state.tooltip_node(&world, hint), None, "a hint has no hint of its own");
    {
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(authored::tag(view, hint), Some(UIPopupTag::Tooltip));
        assert_eq!(view.text(hint), Some("Save the scene"));
        assert_eq!(view.parent(hint), Some(state.root()));
        assert_eq!(
            authored::anchor(&world, &state, hint),
            Some(UIPopupAnchor::Element(save))
        );
        assert_eq!(authored::placement(view, hint).side, acacia_ui_api::UIPopupSide::Top);
        let style = view.style(hint);
        assert_eq!(style.pointer_events, acacia_ui_style::PointerEvents::None);

        // The root is `html`: `body` is the last child it was written with, and
        // the hint hangs after it.
        let root = state.root();
        let last = state.find_authored_node(&world, "last").expect("last");
        let body = view.parent(last).expect("body");
        assert_eq!(view.parent(body), Some(root));
        let selector = format!("{} > :last-child", view.tag(root));
        assert_eq!(
            state.find_all_selector(&world, &selector),
            Some(vec![body]),
            "no selector counts the hint among the root's children"
        );
    }

    assert!(state.set_value_slot(&mut world, save, "title", "Store the scene"));
    assert_eq!(state.text_at(&world, hint).as_deref(), Some("Store the scene"));
    assert_eq!(state.tooltip_node(&world, save), Some(hint), "one hint per element");

    assert!(state.set_value_slot(&mut world, save, "title", ""));
    assert!(state.is_hidden_at(&world, hint), "an emptied title hides the hint");

    assert!(state.set_value_slot(&mut world, blank, "title", "Now it speaks"));
    let late = state
        .tooltip_node(&world, blank)
        .expect("a title written later owns a hint");
    assert_eq!(state.text_at(&world, late).as_deref(), Some("Now it speaks"));
}
