// -----------------------------------------------------------------------
// Scrollbar buttons, track presses and easing.
//
// A box may draw a button at either end of its bar, shown only while the bar
// is hovered, that a click moves the box a step with; may have a press beside
// the thumb drag the box rather than page it; and may ease the parts of its bar
// to a new look rather than jump. These cover each against what is painted and
// where the box goes, on a clock the test drives.
// -----------------------------------------------------------------------

#[test]
fn a_press_on_the_bar_of_a_menu_that_scrolls_leaves_it_open() {
    let rule = "#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; }";
    assert!(MODAL_DOC.contains(rule) && MODAL_DOC.contains(r#"<div id="menu"></div>"#));
    let doc = MODAL_DOC
        .replace(
            rule,
            "#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; \
             overflow-y: scroll; } #row { width: 60px; height: 60px; }",
        )
        .replace(
            r#"<div id="menu"></div>"#,
            r#"<div id="menu"><div id="row"></div></div>"#,
        );
    let (mut world, canvas) = navigation_world(&doc);
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    // The menu opens at 0,80, and its bar runs down x 48..60.
    press_at(&mut world, [54.0, 90.0]);
    assert!(
        up(&world, canvas, menu),
        "a menu's bar is drawn by the menu, so a press on it is a press on the menu"
    );
    assert_eq!(closed(&world), Vec::new());
}

#[test]
fn pointer_on_scrollbar_keeps_owner_hover_while_leaving_hovered_node_none() {
    let (mut world, entity) = scroll_canvas(
        "",
        r#"<div id="under" style="width: 100px; height: 100px;"></div>"#,
    );
    let viewport = node_index(&world, entity, "#viewport");
    let under = node_index(&world, entity, "#under");

    // Hovering inside content sets hovered_node to under and gives viewport :hover.
    pointer_at(&mut world, [40.0, 25.0], &[]);
    {
        let state = canvas(&world, entity);
        assert_eq!(state.hovered_node, Some(under));
        assert!(
            world
                .get::<acacia_ui_mount::components::UIControlState>(viewport)
                .unwrap()
                .pseudo_state
                .contains(PseudoState::HOVER)
        );
    }

    // Moving onto the bar clears hovered_node (so under isn't hovered), while
    // keeping PseudoState::HOVER on viewport.
    pointer_at(&mut world, [94.0, 40.0], &[]);
    let state = canvas(&world, entity);
    assert_eq!(state.hovered_node, None);
    assert!(
        !world
            .get::<acacia_ui_mount::components::UIControlState>(under)
            .unwrap()
            .pseudo_state
            .contains(PseudoState::HOVER)
    );
    assert!(
        world
            .get::<acacia_ui_mount::components::UIControlState>(viewport)
            .unwrap()
            .pseudo_state
            .contains(PseudoState::HOVER)
    );
    assert_eq!(
        scroll::bar::hovered(&state, viewport),
        Some(acacia_ui_mount::systems::scroll::bar::BarHover {
            axis: 1,
            part: acacia_ui_mount::systems::scroll::bar::Part::Track,
            pressed: None,
        })
    );
}
