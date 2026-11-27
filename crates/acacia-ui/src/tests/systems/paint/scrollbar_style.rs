// -----------------------------------------------------------------------
// Styled scrollbars.
//
// A box's `scrollbar-*` style says how deep its bars are, where the thumb sits
// in them, and their colours at rest and while a pointer is on the bar or is
// dragging its thumb. These cover each state against what was painted.
// -----------------------------------------------------------------------

/// A thin red thumb on no track at rest that thickens on a green track while
/// the bar is hovered: the shape of Slint's Fluent bar, in colours a test can
/// tell apart, with 40 of the 50 pixels the bar runs left for the thumb.
pub(in crate::systems) const STYLED_BAR: &str = "scrollbar-size: 14px; scrollbar-thumb-size: 2px; \
    scrollbar-hover-thumb-size: 6px; scrollbar-thumb-inset: 4px; \
    scrollbar-track-inset: 5px; scrollbar-thumb-min-length: 16px; scrollbar-radius: 7px; \
    scrollbar-thumb-color: #ff0000; scrollbar-track-color: transparent; \
    scrollbar-hover-track-color: #00ff00;";

pub(in crate::systems) const STYLED_THUMB: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
pub(in crate::systems) const STYLED_HOVER_TRACK: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The rectangles painted in `fill`, as `[x, y, width, height]`, each with the
/// radius of its corners.
pub(in crate::systems) fn painted_in(world: &World, fill: [f32; 4]) -> Vec<([f32; 4], f32)> {
    world
        .resource::<UiDrawList>()
        .rect_instances
        .iter()
        .filter(|rect| rect.color == fill)
        .map(|rect| {
            (
                [
                    rect.position[0],
                    rect.position[1],
                    rect.size[0],
                    rect.size[1],
                ],
                rect.corner_radii[0],
            )
        })
        .collect()
}

#[test]
fn a_styled_bar_is_drawn_at_its_own_depth_and_colours_at_rest() {
    let (world, _) = bar_canvas(STYLED_BAR, HALF_ON_SCREEN);

    assert_eq!(
        painted_in(&world, STYLED_HOVER_TRACK),
        vec![],
        "a transparent track paints nothing"
    );
    assert_eq!(
        painted_in(&world, STYLED_THUMB),
        vec![([94.0, 5.0, 2.0, 20.0], 1.0)],
        "the thumb is 2 pixels deep, 4 in from the edge, and half the room \
         the insets leave, rounded to half its depth"
    );
}
