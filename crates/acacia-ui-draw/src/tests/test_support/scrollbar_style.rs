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
pub const STYLED_BAR: &str = "scrollbar-size: 14px; scrollbar-thumb-size: 2px; \
    scrollbar-hover-thumb-size: 6px; scrollbar-thumb-inset: 4px; \
    scrollbar-track-inset: 5px; scrollbar-thumb-min-length: 16px; scrollbar-radius: 7px; \
    scrollbar-thumb-color: #ff0000; scrollbar-track-color: transparent; \
    scrollbar-hover-track-color: #00ff00;";

pub const STYLED_THUMB: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

pub const STYLED_HOVER_TRACK: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The rectangles painted in `fill`, as `[x, y, width, height]`, each with the
/// radius of its corners.
pub fn painted_in(world: &World, fill: [f32; 4]) -> Vec<([f32; 4], f32)> {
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
