// -----------------------------------------------------------------------
// Styled scrollbars.
//
// A box's `::-acacia-scrollbar*` rules say how deep its bars are, where the
// thumb sits in them, and their colours at rest and while hovered or held.
// -----------------------------------------------------------------------

/// A thin red thumb on no track at rest that thickens while hovered, on a
/// green hovered bar strip, with 40 of the 50 pixels left for the thumb.
pub const STYLED_BAR: &str = "
#viewport::-acacia-scrollbar { width: 14px; border-radius: 7px; background-color: transparent; }
#viewport::-acacia-scrollbar:hover { background-color: #00ff00; }
#viewport::-acacia-scrollbar-track { padding: 5px; }
#viewport::-acacia-scrollbar-thumb {
    width: 2px; min-height: 16px; margin: 4px; border-radius: 7px;
    background-color: #ff0000;
}
#viewport::-acacia-scrollbar-thumb:hover { width: 6px; }
";

pub const STYLED_THUMB: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

pub const STYLED_HOVER_TRACK: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// The rectangles painted in `fill`, as `[x, y, width, height]`, each with the
/// radius of its corners.
pub fn painted_in(world: &World, fill: [f32; 4]) -> Vec<([f32; 4], f32)> {
    world
        .resource::<UIDrawList>()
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
