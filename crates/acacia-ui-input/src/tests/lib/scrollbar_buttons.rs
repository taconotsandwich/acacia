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
        UiPopupBehavior::menu(),
    );

    // The menu opens at 0,80, and its bar runs down x 48..60.
    press_at(&mut world, [54.0, 90.0]);
    assert!(
        up(&world, canvas, menu),
        "a menu's bar is drawn by the menu, so a press on it is a press on the menu"
    );
    assert_eq!(closed(&world), Vec::new());
}
