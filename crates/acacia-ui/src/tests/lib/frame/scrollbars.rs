// -----------------------------------------------------------------------
// Derived scrollbars.
//
// A scrollbar is derived from the same area a wheel is routed against and is
// no part of the document. These cover what is drawn, where the thumb sits,
// what a pointer on one does, what a pointer on one is kept from doing, and
// what `overflow` and `scrollbar-width` decide.
// -----------------------------------------------------------------------

#[test]
fn a_thumb_sits_where_the_content_it_stands_for_sits() {
    let (mut world, _) = bar_canvas("", HALF_ON_SCREEN);

    // A fifth of the 50 pixels of travel.
    wheel_at(&mut world, [20.0, 20.0], [0.0, -10.0]);
    ui_paint_system(&mut world);

    let (_, thumbs) = painted_bars(&world);
    assert_eq!(
        thumbs,
        vec![[88.0, 5.0, 12.0, 25.0]],
        "a fifth of the way down the content is a fifth of the way down the track"
    );
}

#[test]
fn a_wheel_over_a_bar_scrolls_the_box_the_bar_belongs_to() {
    let (mut world, entity) = bar_canvas("", HALF_ON_SCREEN);

    // The track runs down x 88..100, drawn over the box's own content.
    wheel_at(&mut world, [94.0, 12.0], [0.0, -10.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 10.0],
        "a bar stands for its box, so a wheel over the bar scrolls that box"
    );
}

#[test]
fn dragging_a_thumb_puts_the_box_where_the_thumb_now_points() {
    let (mut world, entity) = bar_canvas("", HALF_ON_SCREEN);

    // Take hold of the middle of the thumb, then move down by a fifth of the
    // travel the thumb has.
    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "taking hold of a thumb moves nothing by itself"
    );

    pointer_at(&mut world, [94.0, 17.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 10.0],
        "the box goes where the thumb the pointer is holding now points"
    );

    // The hold ends with the button, so the pointer moving on moves nothing.
    pointer_at(&mut world, [94.0, 17.0], &[]);
    pointer_at(&mut world, [94.0, 40.0], &[]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 10.0],
        "a pointer that let go is holding nothing"
    );
}

#[test]
fn a_thumb_let_go_mid_travel_puts_the_box_where_the_release_happened() {
    let (mut world, entity) = bar_canvas("", HALF_ON_SCREEN);

    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    // The travel and the release arrive in one frame.
    pointer_at(&mut world, [94.0, 17.0], &[]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 10.0],
        "the thumb follows the pointer to where it let go"
    );
}

#[test]
fn transformed_scrollbar_thumbs_follow_pointer_movement_in_their_own_space() {
    for (transform, down, moved) in [
        (
            "translate(10px, 20px) scale(2)",
            [198.0, 44.0],
            [198.0, 54.0],
        ),
        (
            "translate(150px, 20px) rotate(90deg)",
            [138.0, 114.0],
            [133.0, 114.0],
        ),
    ] {
        let css = format!("transform-origin: 0 0; transform: {transform};");
        let (mut world, entity) = bar_canvas(&css, HALF_ON_SCREEN);
        pointer_at(&mut world, down, &["LeftButton"]);
        assert!(
            canvas(&world, entity).scrollbar_grab.is_some(),
            "{transform}"
        );
        pointer_at(&mut world, moved, &["LeftButton"]);
        let offset = offset_of(&world, entity, "#viewport");
        assert_eq!(offset[0], 0.0, "{transform}");
        assert!((offset[1] - 10.0).abs() < 0.001, "{transform}: {offset:?}");
        pointer_at(&mut world, moved, &[]);
        assert!(canvas(&world, entity).scrollbar_grab.is_none());
    }
}

#[test]
fn a_collapsed_scrollbar_cannot_capture_a_pointer() {
    let (mut world, entity) = bar_canvas("transform: scale(0);", HALF_ON_SCREEN);
    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    assert!(canvas(&world, entity).scrollbar_grab.is_none());
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
}

#[test]
fn a_hidden_scrollbar_cannot_capture_a_pointer() {
    let (mut world, entity) = bar_canvas("visibility: hidden;", HALF_ON_SCREEN);
    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    assert!(canvas(&world, entity).scrollbar_grab.is_none());
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
}

#[test]
fn pressing_the_track_pages_toward_the_press() {
    let (mut world, entity) = bar_canvas("", HALF_ON_SCREEN);
    let viewport = node_index(&world, entity, "#viewport");

    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "a page is the viewport less one line of what was on screen"
    );
    assert_eq!(
        frame_scrolls(&world),
        vec![(viewport, [0.0, 30.0])],
        "a paged box reports the pixels it took like any other scroll"
    );

    // Held rather than pressed again: paging is per press, so the box stays.
    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "a pointer left down on the track does not run away with the box"
    );
}

#[test]
fn a_pointer_on_a_bar_reaches_nothing_the_bar_is_drawn_over() {
    let under = r#"<div id="under" tabindex="0" style="top: 0; width: 100px; height: 100px;"></div>"#;
    let (mut world, entity) = bar_canvas("", under);
    let under = node_index(&world, entity, "#under");

    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.focused_node, None,
            "a press on a scrollbar is no press on the element beneath it"
        );
        assert_eq!(
            state.hovered_node, None,
            "a pointer on a scrollbar is over nothing at all"
        );
    }
    assert!(
        !frame_kinds(&world).contains(&(UIEventId::Press, UIEventPhase::Start)),
        "a bar is no element, so nothing was pressed"
    );

    // The same element, pressed beside the bar rather than under it. The
    // pointer lets go first, because a press is the button going down.
    pointer_at(&mut world, [40.0, 40.0], &[]);
    pointer_at(&mut world, [40.0, 40.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(under),
        "a press that misses the bar reaches the element it landed on"
    );
}

#[test]
fn a_page_key_scrolls_the_box_the_focus_sits_in() {
    let focusable = r#"<div id="under" tabindex="0" style="top: 0; width: 60px; height: 100px;"></div>"#;
    let (mut world, entity) = bar_canvas("", focusable);

    pointer_at(&mut world, [30.0, 20.0], &["LeftButton"]);
    assert!(
        canvas(&world, entity).focused_node.is_some(),
        "the press should have focused the element inside the box"
    );

    key_frame(&mut world, [30.0, 20.0], &["PageDown"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "a page key pages the box the focused element sits in"
    );

    key_frame(&mut world, [30.0, 20.0], &["Home"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "home goes to the top of what the box holds"
    );

    key_frame(&mut world, [30.0, 20.0], &["End"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 50.0],
        "end goes as far as the content reaches"
    );
}

#[test]
fn a_thumb_is_let_go_of_where_the_pointer_let_go_of_it() {
    let (mut world, entity) = bar_canvas("", HALF_ON_SCREEN);

    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 17.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 17.0], &[]);

    // A press elsewhere is a press on what is there, not on the thumb the
    // pointer used to hold: a hold that outlived its button would drag the box
    // along with whatever the pointer does next.
    pointer_at(&mut world, [30.0, 30.0], &["LeftButton"]);
    pointer_at(&mut world, [30.0, 10.0], &["LeftButton"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 10.0],
        "a pointer that let go of a thumb is not still holding it later"
    );
}

#[test]
fn arrows_are_left_to_what_moves_the_focus() {
    let focusable = r#"<div id="under" tabindex="0" style="top: 0; width: 60px; height: 100px;"></div>"#;
    let (mut world, entity) = bar_canvas("", focusable);

    pointer_at(&mut world, [30.0, 20.0], &["LeftButton"]);
    key_frame(&mut world, [30.0, 20.0], &["ArrowDown"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "an arrow moves the focus, so a box the focus sits in does not take it"
    );
}
