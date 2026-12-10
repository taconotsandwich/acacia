// -----------------------------------------------------------------------
// Derived scrollbars.
//
// A scrollbar is derived from the same area a wheel is routed against and is
// no part of the document. These cover what is drawn, where the thumb sits,
// what a pointer on one does, what a pointer on one is kept from doing, and
// what `overflow` and `scrollbar-width` decide.
// -----------------------------------------------------------------------

/// A 100x50 scroll container at the canvas origin holding `content`, with
/// `viewport_css` added to it, laid out and painted once.
pub fn bar_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let (mut world, entity) = scroll_canvas(viewport_css, content);
    ui_paint_system(&mut world);
    (world, entity)
}

/// The rectangles the scrollbars painted, track and thumb apart, as
/// `[x, y, width, height]`.
pub fn painted_bars(world: &World) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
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
pub const HALF_ON_SCREEN: &str =
    r#"<div id="content" style="top: 0; width: 100px; height: 100px;"></div>"#;
