// Clipping is nested, so the frame states each box's clip once, in one tree,
// and a draw batch or a hit test names the node it sits under. What the
// scissor cuts and what the pointer reaches are then the same answer read
// twice.

/// Paint `body` over a canvas that paints nothing of its own.
pub(crate) fn clipped_canvas(body: &str) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ margin: 0; padding: 0; width: 100%; height: 100%;",
            " position: relative; }}",
            "{}",
            "</style>",
            "{}"
        ),
        CLIP_RULES, body
    );
    let (mut world, entity) = input_canvas(&html, 200, 200);
    ui_paint_system(&mut world);
    (world, entity)
}

/// Every box below is absolutely placed, so its border box is exactly the
/// rectangle its own clip states.
pub(crate) const CLIP_RULES: &str = concat!(
    "div { position: absolute; }",
    "#outer { left: 0; top: 0; width: 100px; height: 100px;",
    " overflow: hidden; background-color: #0000ff; }",
    "#inner { left: 50px; top: 50px; width: 100px; height: 100px;",
    " overflow: hidden; background-color: #00ff00; }"
);
