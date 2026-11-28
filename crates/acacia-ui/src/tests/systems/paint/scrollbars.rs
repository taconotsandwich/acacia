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
pub(in crate::systems) fn bar_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let (mut world, entity) = scroll_canvas(viewport_css, content);
    ui_paint_system(&mut world);
    (world, entity)
}

/// The rectangles the scrollbars painted, track and thumb apart, as
/// `[x, y, width, height]`.
pub(in crate::systems) fn painted_bars(world: &World) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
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
        of(acacia_ui_mount::systems::scroll::bar::TRACK_FILL),
        of(acacia_ui_mount::systems::scroll::bar::THUMB_FILL),
    )
}

/// A 100x100 box in the 100x50 viewport: half the content is on screen, so the
/// thumb is half the track and the box has 50 pixels to travel.
pub(in crate::systems) const HALF_ON_SCREEN: &str =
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
