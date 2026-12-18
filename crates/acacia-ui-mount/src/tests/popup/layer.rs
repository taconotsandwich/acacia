// -----------------------------------------------------------------------
// The list of what is open.
//
// The layer holds node indices and no tree, which is the whole claim these
// cover: a popup is the document's own element shown somewhere else, so
// opening one changes the list and nothing about the document.
// -----------------------------------------------------------------------

/// A document with two boxes that could be popups and one to anchor them to.
const MARKUP: &str = r#"<!DOCTYPE html><html><body>
  <div id="bar"><div id="menu"><span id="item">open</span></div></div>
  <div id="other"></div>
</body></html>"#;

/// One mount of `MARKUP`. Nothing here is laid out: the list is bookkeeping,
/// and where its entries land is [`place_popup`]'s question rather than this
/// module's.
fn mount() -> MountedUIInstance {
    MountedUIInstance::new(Arc::new(crate::test_support::document(MARKUP)), None)
}

/// The node an authored id names.
fn node(state: &MountedUIInstance, authored_id: &str) -> u32 {
    state
        .find_authored_node(authored_id)
        .expect("test document authors this id")
}

/// Below the anchor, against its start edge.
fn below() -> UIPopupPlacement {
    placement(UIPopupSide::Bottom, UIPopupAlignment::Start)
}

#[test]
fn opening_a_popup_records_it_and_says_that_it_did() {
    let mut state = mount();
    let (menu, bar) = (node(&state, "menu"), node(&state, "bar"));
    state.for_each_live_node_mut(|mut mounted| {
        mounted.clear_dirty(DirtyFlags::all());
    });

    assert!(
        state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain()),
        "a node that was not open opens"
    );
    assert!(state.view().is_open_popup(menu));
    assert_eq!(state.popups.len(), 1);
    assert_eq!(
        state.popups.entry(menu).map(OpenPopup::side),
        Some(UIPopupSide::Bottom),
        "the side it opened on is the one it asked for until a pass says otherwise"
    );
    assert_eq!(
        state.popups.entry(menu).and_then(OpenPopup::origin),
        None,
        "and it has no position until a pass has measured it"
    );
    assert!(
        state
            .view()
            .live_node(menu)
            .unwrap()
            .state()
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY),
        "being projected is a used-value change, so the styles have to be said \
         again and the document laid out around what left its flow"
    );
}

#[test]
fn opening_an_open_popup_again_restates_it_without_reordering_the_layer() {
    let mut state = mount();
    let (menu, other, bar) = (
        node(&state, "menu"),
        node(&state, "other"),
        node(&state, "bar"),
    );

    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());
    state.open_popup(other, UIPopupAnchor::Element(bar), below(), plain());

    assert!(
        !state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain()),
        "a popup asked for exactly what it already has has not opened again"
    );
    assert!(
        state.open_popup(
            menu,
            UIPopupAnchor::Point([10.0, 10.0]),
            placement(UIPopupSide::Left, UIPopupAlignment::End),
            plain(),
        ),
        "and one asked for somewhere else has changed"
    );
    assert_eq!(
        state.popups.entry(menu).map(|popup| popup.anchor),
        Some(UIPopupAnchor::Point([10.0, 10.0])),
        "to what it was asked for"
    );
    assert_eq!(
        state
            .popups
            .iter()
            .map(|popup| popup.node)
            .collect::<Vec<_>>(),
        vec![menu, other],
        "a popup already on screen keeps its place in the order, so a caller \
         that repeats itself does not raise it over what is above it"
    );
}

#[test]
fn the_layer_holds_popups_in_the_order_they_opened() {
    let mut state = mount();
    let (menu, other, bar) = (
        node(&state, "menu"),
        node(&state, "other"),
        node(&state, "bar"),
    );

    state.open_popup(other, UIPopupAnchor::Element(bar), below(), plain());
    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());
    state.close_popup(other);
    state.open_popup(other, UIPopupAnchor::Element(bar), below(), plain());

    assert_eq!(
        state
            .popups
            .iter()
            .map(|popup| popup.node)
            .collect::<Vec<_>>(),
        vec![menu, other],
        "one closed and opened again is newly open, so it goes on top"
    );
}

#[test]
fn closing_says_whether_one_was_open() {
    let mut state = mount();
    let (menu, bar) = (node(&state, "menu"), node(&state, "bar"));
    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());

    assert!(state.close_popup(menu), "one was open");
    assert!(!state.view().is_open_popup(menu));
    assert!(state.popups.is_empty());
    assert!(!state.close_popup(menu), "and now none is");
}

#[test]
fn closing_every_popup_empties_the_layer() {
    let mut state = mount();
    let (menu, other, bar) = (
        node(&state, "menu"),
        node(&state, "other"),
        node(&state, "bar"),
    );

    assert!(!state.close_all_popups(), "nothing to close");

    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());
    state.open_popup(other, UIPopupAnchor::Element(bar), below(), plain());

    assert!(state.close_all_popups());
    assert!(state.popups.is_empty());
}

#[test]
fn a_node_the_document_does_not_have_is_not_a_popup() {
    let mut state = mount();
    let missing = state.node_count() as u32;

    assert!(!state.open_popup(missing, UIPopupAnchor::Point([0.0, 0.0]), below(), plain()));
    assert!(state.popups.is_empty());
}

#[test]
fn an_open_popup_is_neither_copied_nor_reparented() {
    let mut state = mount();
    let (menu, item, bar) = (
        node(&state, "menu"),
        node(&state, "item"),
        node(&state, "bar"),
    );
    let length = state.node_count();
    let parent = crate::test_support::fixture_dom(&state.document).nodes[menu as usize].parent;
    let children = crate::test_support::fixture_dom(&state.document).nodes[menu as usize]
        .children
        .clone();

    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());

    assert_eq!(
        state.node_count(),
        length,
        "the document a popup is open in is the same length as one with none: \
         nothing was cloned into it"
    );
    assert_eq!(
        crate::test_support::fixture_dom(&state.document).nodes[menu as usize].parent,
        parent,
        "the popup is still the child it was authored as: nothing was moved"
    );
    assert_eq!(
        crate::test_support::fixture_dom(&state.document).nodes[menu as usize].children,
        children,
        "and still holds what it was authored holding"
    );
    assert_eq!(
        state.find_authored_node("menu"),
        Some(menu),
        "so the identity it was mounted with is the identity it has, and one \
         command reaches it open or closed"
    );
    assert_eq!(
        state.find_authored_node("item"),
        Some(item),
        "which is true of everything inside it too"
    );
    assert!(
        !state.view().is_open_popup(item),
        "being inside a popup is not being one: the projection is the root's"
    );
}

#[test]
fn place_open_popups_computes_origins_from_mounted_boxes() {
    let html = r#"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; width: 200px; height: 200px; }
    #bar { position: absolute; left: 20px; top: 20px; width: 40px; height: 20px; }
    #menu { width: 60px; height: 30px; }
    </style></head><body><div id="bar"><div id="menu" popover="auto"></div></div></body></html>"#;
    let (mut world, canvas) = crate::test_support::systems::navigation_world(html);
    let mut state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let menu = state.find_authored_node("menu").unwrap();
    let bar = state.find_authored_node("bar").unwrap();
    state.open_popup(menu, UIPopupAnchor::Element(bar), below(), plain());
    assert_eq!(state.popups.entry(menu).and_then(OpenPopup::origin), None);
    state.place_open_popups();
    assert!(state.popups.entry(menu).and_then(OpenPopup::origin).is_some());
}
