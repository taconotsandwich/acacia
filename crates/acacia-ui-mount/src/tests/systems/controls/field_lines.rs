//! Where a text field puts each line it paints: against the side its
//! `text-align` names, measured line by line, wherever on the canvas the field
//! sits. The caret and a press both read the line from there.

use acacia_ecs::World;
use acacia_ui_text::ShapedLine;

use crate::mounted::UiDocumentStore;
use crate::systems::controls::{text_input_caret_rect, text_input_hit};
use crate::systems::{ui_layout_system, ui_style_resolution_system, ui_text_shaping_system};
use crate::test_support::systems::{canvas, input_canvas, node_index};

/// Mount `field`, a 200x60 box at `top` with no padding or border, aligned
/// `align`, write `value` into it with the caret after the value, and lay the
/// canvas out again.
fn holding(field: &str, top: f32, align: &str, value: &str) -> (World, acacia_core::Entity, u32) {
    let html = format!(
        r#"<style>
        html, body {{ width:100%; height:100%; margin:0; padding:0; position:relative; }}
        #f {{ position:absolute; left:0; top:{top}px; width:200px; height:60px; padding:0;
              border-width:0; font-size:20px; line-height:24px; text-align:{align}; }}
        </style>{field}"#
    );
    let (mut world, entity) = input_canvas(&html, 300, 300);
    let node = node_index(&world, entity, "#f");
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("the canvas is mounted");
        let mut live = state.live_node_mut(node).expect("field is live");
        assert_eq!(live.write_text(value), Ok(true));
        live.text_field_mut().seat_after(value);
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    (world, entity, node)
}

/// How far a shaped line reaches: the far edge of its last glyph.
fn reach(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}

#[test]
fn a_right_aligned_field_ends_its_line_on_its_right_edge() {
    let (world, entity, field) = holding(r#"<input id="f">"#, 0.0, "right", "abc");
    let state = canvas(&world, entity);
    let caret = text_input_caret_rect(&state, field).expect("a laid out field has a caret");
    assert!(
        (caret.x - 200.0).abs() < 1e-3,
        "the caret after the value stands on the right edge, at {}",
        caret.x
    );
}

#[test]
fn a_press_on_a_line_of_a_field_low_on_the_canvas_reads_that_line() {
    let (world, entity, field) = holding(r#"<textarea id="f"></textarea>"#, 100.0, "right", "a\nabcdefgh");
    let state = canvas(&world, entity);
    let lines = &state.shaped_text[&field].lines;
    assert_eq!(lines.len(), 2, "the value breaks into two lines");
    let (short, long) = (reach(&lines[0]), reach(&lines[1]));
    assert!(long > short + 20.0, "the second line is the longer: {short} and {long}");

    let first = text_input_hit(&state, field, [200.0 - short + 1.0, 112.0]).expect("the field is laid out");
    assert_eq!(
        first.offset, 0,
        "a press just inside the short line lands before its text"
    );
    let second = text_input_hit(&state, field, [200.0 - long + 1.0, 136.0]).expect("the field is laid out");
    assert_eq!(
        second.offset, 2,
        "a press just inside the long line lands after the break"
    );
}
