pub fn an_open_popup_is_placed_against_the_anchor_it_was_given() {
    let (mut world, entity) = popup_canvas();
    let anchor = node_index(&world, entity, "#anchor");
    let menu = open_menu(&mut world, entity, UIPopupAnchor::Element(anchor));

    let state = canvas(&world, entity);
    assert_eq!(
        state.popups.entry(menu).and_then(OpenPopup::origin),
        Some([80.0, 110.0]),
        "the anchor spans 80..120 across and 90..110 down, so below it and \
         against its start edge is (80, 110)"
    );
    assert_eq!(
        state.popups.entry(menu).map(OpenPopup::side),
        Some(UIPopupSide::Bottom),
        "with room below the anchor there is nothing to flip away from"
    );

    let views = UIWorldViews::new(&world);
    let rect = acacia_ui_mount::systems::coordinates::absolute_layout_rect(
        views.tree(&state),
        &state.layout_tree,
        &state.inline_layout,
        menu,
    )
    .expect("a mounted popup has a box");
    assert_eq!(
        [rect.x(), rect.y(), rect.width(), rect.height()],
        [80.0, 110.0, 60.0, 30.0],
        "and the rect anything reads back is that placement: there is one \
         answer to where a box is, so a caller cannot be told a different one \
         from what is drawn"
    );
}

/// A canvas holding [`POPUP_DOC`], placed and painted once.
pub(crate) fn popup_canvas() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(POPUP_DOC, 200, 200);
    ui_popup_placement_system(&mut world);
    ui_paint_system(&mut world);
    (world, entity)
}

/// Open `#menu` against `anchor` and run the frame that shows it.
pub(crate) fn open_menu(world: &mut World, entity: acacia_core::Entity, anchor: UIPopupAnchor) -> Entity {
    let menu = node_index(world, entity, "#menu");
    with_canvas_mut(world, entity, |world, state| {
        state.open_popup(world, menu, anchor, BELOW, acacia_ui_mount::UIPopupBehavior::default());
    });
    popup_frame(world);
    menu
}

/// `#menu` is written first, inside a clipped column, so everything about a
/// popup that is not a projection is visible in what it does: closed it is
/// drawn under `#cover` and takes 30 pixels of the column's flow, and it is
/// cut off at the column's own edge. `#anchor` is what it opens against, and
/// `#cover` is 200x150 so that it lies over where the popup opens.
pub(crate) const POPUP_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#column {
  position: absolute; left: 0; top: 0;
  width: 200px; height: 40px;
  display: flex; flex-direction: column;
  overflow: hidden;
}
#column[hidden] { display: none; }
#menu { width: 60px; height: 30px; background-color: #000080; }
#after { width: 10px; height: 10px; background-color: #008000; }
#anchor { position: absolute; left: 80px; top: 90px; width: 40px; height: 20px; background-color: #800000; }
#cover { position: absolute; left: 0; top: 0; width: 200px; height: 150px; background-color: #808000; }
</style></head><body>
  <div id="column"><div id="menu"></div><div id="after"></div></div>
  <div id="anchor"></div>
  <div id="cover"></div>
</body></html>"#;

/// Everything a frame does after a popup opened or closed, in schedule order:
/// the styles the change made stale, the layout those change, the placement
/// that reads the settled boxes, and the paint that draws the answer.
pub(crate) fn popup_frame(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_popup_placement_system(world);
    ui_paint_system(world);
}
