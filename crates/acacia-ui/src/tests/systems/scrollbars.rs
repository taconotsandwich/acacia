// -----------------------------------------------------------------------
// Derived scrollbars.
//
// A scrollbar is derived from the same area a wheel is routed against and is
// no part of the document. These cover what is drawn, where the thumb sits,
// what a pointer on one does, what a pointer on one is kept from doing, and
// what `scrollbar-visibility` decides.
// -----------------------------------------------------------------------

/// A 100x50 scroll container at the canvas origin holding `content`, with
/// `viewport_css` added to it, laid out and painted once.
fn bar_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let (mut world, entity) = scroll_canvas(viewport_css, content);
    ui_paint_system(&mut world);
    (world, entity)
}

/// The rectangles the scrollbars painted, track and thumb apart, as
/// `[x, y, width, height]`.
fn painted_bars(world: &World) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let draw_list = world.resource::<UiDrawList>();
    let of = |fill: [f32; 4]| {
        draw_list
            .rect_instances
            .iter()
            .filter(|rect| rect.color == fill)
            .map(|rect| {
                [
                    rect.position[0],
                    rect.position[1],
                    rect.size[0],
                    rect.size[1],
                ]
            })
            .collect::<Vec<_>>()
    };
    (
        of(crate::systems::scroll::bar::TRACK_FILL),
        of(crate::systems::scroll::bar::THUMB_FILL),
    )
}

/// Report one pointer frame and route it, without repainting.
fn pointer_at(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}

/// A 100x100 box in the 100x50 viewport: half the content is on screen, so the
/// thumb is half the track and the box has 50 pixels to travel.
const HALF_ON_SCREEN: &str =
    r#"<div id="content" style="top: 0; width: 100px; height: 100px;"></div>"#;

#[test]
fn a_thumb_is_the_fraction_of_the_content_that_is_on_screen() {
    let (world, _) = bar_canvas("", HALF_ON_SCREEN);
    let (tracks, thumbs) = painted_bars(&world);

    assert_eq!(
        tracks,
        vec![[88.0, 0.0, 12.0, 50.0]],
        "one axis has somewhere to go, so one track is drawn, down the box's own edge"
    );
    assert_eq!(
        thumbs,
        vec![[88.0, 0.0, 12.0, 25.0]],
        "half the content is on screen, so the thumb is half the track and starts at the top"
    );
}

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
fn visibility_says_whether_a_bar_is_drawn_at_all() {
    let fits = r#"<div id="content" style="top: 0; width: 100px; height: 20px;"></div>"#;
    // `overflow: scroll` makes both axes scroll containers, so `always` draws
    // two bars however little either of them has to say.
    for (css, content, expected) in [
        ("", fits, 0),
        ("", HALF_ON_SCREEN, 2),
        ("scrollbar-visibility: always;", fits, 4),
        ("scrollbar-visibility: always;", HALF_ON_SCREEN, 4),
        ("scrollbar-visibility: hidden;", HALF_ON_SCREEN, 0),
        // A box `visibility` hides draws nothing, its bars included.
        ("visibility: hidden;", HALF_ON_SCREEN, 0),
    ] {
        let (world, _) = bar_canvas(css, content);
        let (tracks, thumbs) = painted_bars(&world);
        assert_eq!(
            tracks.len() + thumbs.len(),
            expected,
            "`{css}` over content that reaches {content} drew the wrong bars"
        );
    }
}

#[test]
fn a_box_showing_both_bars_keeps_them_out_of_each_others_corner() {
    let wide = r#"<div id="content" style="top: 0; width: 200px; height: 100px;"></div>"#;
    let (world, _) = bar_canvas("", wide);
    let (mut tracks, _) = painted_bars(&world);
    tracks.sort_by(|left, right| left[0].total_cmp(&right[0]));

    assert_eq!(
        tracks,
        vec![[0.0, 38.0, 88.0, 12.0], [88.0, 0.0, 12.0, 38.0]],
        "each track stops one thickness short of the corner the other one takes"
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
fn a_bar_behind_a_modal_popup_is_out_of_reach_like_everything_behind_it() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 50px; overflow: scroll; }
#content { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#anchor { position: absolute; left: 120px; top: 0; width: 60px; height: 20px; }
#dialog { position: absolute; left: 120px; top: 100px; width: 60px; height: 30px; }
</style></head><body><div id="viewport"><div id="content"></div></div><div id="anchor"></div><div id="dialog"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let dialog = node_index(&world, entity, "#dialog");
    let anchor = node_index(&world, entity, "#anchor");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .open_popup(
            dialog,
            UiPopupAnchor::Element(anchor),
            BELOW,
            crate::popup::UiPopupBehavior::modal(),
        );
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);

    // The thumb, taken hold of and dragged.
    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 17.0], &["LeftButton"]);
    assert!(
        canvas(&world, entity).scrollbar_grab.is_none(),
        "a modal popup keeps the pointer off every bar behind it"
    );
    pointer_at(&mut world, [94.0, 17.0], &[]);

    // The track, pressed.
    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 40.0], &[]);

    // The wheel, turned over the bar.
    wheel_at(&mut world, [94.0, 12.0], [0.0, -10.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a bar behind a modal popup is pressed, dragged and wheeled by nothing"
    );
}

#[test]
fn a_menu_open_over_a_bar_takes_the_pointer_from_it() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 50px; overflow: scroll; }
#content { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#anchor { position: absolute; left: 60px; top: 0; width: 20px; height: 10px; }
#menu { position: absolute; left: 0; top: 0; width: 60px; height: 30px; }
#item { width: 60px; height: 30px; }
</style></head><body><div id="viewport"><div id="content"></div></div><div id="anchor"></div><div id="menu"><div id="item"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let menu = node_index(&world, entity, "#menu");
    let item = node_index(&world, entity, "#item");
    let anchor = node_index(&world, entity, "#anchor");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .open_popup(
            menu,
            UiPopupAnchor::Element(anchor),
            BELOW,
            crate::popup::UiPopupBehavior::menu(),
        );
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);

    // The menu covers x 60..120 and y 10..40, over the thumb at x 88..100.
    pointer_at(&mut world, [94.0, 20.0], &[]);
    pointer_at(&mut world, [94.0, 20.0], &["LeftButton"]);
    {
        let state = canvas(&world, entity);
        assert!(
            state.scrollbar_grab.is_none(),
            "a bar under an open menu is out of reach where the menu covers it"
        );
        assert_eq!(
            state.hovered_node,
            Some(item),
            "the pointer is over the menu drawn on top of the bar"
        );
        assert!(
            state.popups.is_open(menu),
            "a press on the menu is no press away from it"
        );
    }
    pointer_at(&mut world, [94.0, 20.0], &[]);
    wheel_at(&mut world, [94.0, 20.0], [0.0, -10.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a wheel over the menu does not reach the bar beneath it"
    );

    // Beside the menu the bar is still there to be wheeled.
    wheel_at(&mut world, [94.0, 45.0], [0.0, -10.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);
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
    let under = r#"<div id="under" tab-index="0" style="top: 0; width: 100px; height: 100px;"></div>"#;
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
        !frame_kinds(&world).contains(&(UiEventId::Press, UiEventPhase::Start)),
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
    let focusable = r#"<div id="under" tab-index="0" style="top: 0; width: 60px; height: 100px;"></div>"#;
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
    let focusable = r#"<div id="under" tab-index="0" style="top: 0; width: 60px; height: 100px;"></div>"#;
    let (mut world, entity) = bar_canvas("", focusable);

    pointer_at(&mut world, [30.0, 20.0], &["LeftButton"]);
    key_frame(&mut world, [30.0, 20.0], &["ArrowDown"]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "an arrow moves the focus, so a box the focus sits in does not take it"
    );
}
