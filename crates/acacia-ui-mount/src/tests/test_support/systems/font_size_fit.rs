//! What `font-size-fit` shapes: the largest size in its range, in half-pixel
//! steps, at which the text's line fits its box, or the smallest when none
//! does.

use super::*;
use acacia_ui_text::ShapedText;

/// Lay out one `width`-wide `div` reading `text` on one line under `css`, its
/// line height 1.25 times whatever size it is shaped at.
pub fn fitted_canvas(css: &str, text: &str, width: u32) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; align-items: flex-start; }}",
            "#t {{ display: flex; width: {}px; font-size: 16px; line-height: 1.25; ",
            "white-space: nowrap; {} }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        width, css, text
    );
    input_canvas(&html, 640, 320)
}

pub fn text_shape(world: &World, entity: acacia_core::Entity) -> ShapedText {
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(world, entity, "#t");
    let text_node = state.dom().node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .expect("the text is shaped")
        .clone()
}

pub fn shape(css: &str, text: &str, width: u32) -> ShapedText {
    let (world, entity) = fitted_canvas(css, text, width);
    text_shape(&world, entity)
}

/// The size a shape was taken at, read back from the line height that
/// resolved against it.
pub fn shaped_size(shaped: &ShapedText) -> f32 {
    shaped.lines[0].line_height / 1.25
}
