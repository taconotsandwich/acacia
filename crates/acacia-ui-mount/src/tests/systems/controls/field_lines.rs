//! Where a text field puts each line it paints: against the side its
//! `text-align` names, measured line by line, wherever on the canvas the field
//! sits. The caret and a press both read the line from there.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::{ShapedLine, TextFieldState};

use crate::components::UIControlState;
use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::field_scroll::field_scroll;
use crate::systems::controls::{text_input_caret_rect, text_input_hit};
use crate::systems::coordinates::field_clip_rect;
use crate::systems::{ui_layout_system, ui_style_resolution_system, ui_text_shaping_system};
use crate::test_support::systems::{canvas, input_canvas, node_index, with_canvas_mut};

/// Mount `field`, a 200x60 box at `top` with no padding or border, aligned
/// `align`, write `value` into it with the caret after the value, and lay the
/// canvas out again.
fn holding(field: &str, top: f32, align: &str, value: &str) -> (World, Entity, Entity) {
    let html = format!(
        r#"<style>
        html, body {{ width:100%; height:100%; margin:0; padding:0; position:relative; }}
        #f {{ position:absolute; left:0; top:{top}px; width:200px; height:60px; padding:0;
              border-width:0; font-size:20px; line-height:24px; text-align:{align}; }}
        </style>{field}"#
    );
    let (mut world, entity) = input_canvas(&html, 300, 300);
    let node = node_index(&world, entity, "#f");
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(state.write_text_slot(world, node, value), Ok(true));
        world
            .get_component_mut::<UIControlState>(node)
            .expect("field is live")
            .text_field
            .get_or_insert_with(TextFieldState::default)
            .seat_after(value);
    });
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
    let caret = text_input_caret_rect(&world, &state, field).expect("a laid out field has a caret");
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
    let shaped = state.shaped_text(&world, field).expect("field is shaped");
    let lines = &shaped.lines;
    assert_eq!(lines.len(), 2, "the value breaks into two lines");
    let (short, long) = (reach(&lines[0]), reach(&lines[1]));
    assert!(long > short + 20.0, "the second line is the longer: {short} and {long}");

    let first = text_input_hit(&world, &state, field, [200.0 - short + 1.0, 112.0]).expect("the field is laid out");
    assert_eq!(
        first.offset, 0,
        "a press just inside the short line lands before its text"
    );
    let second = text_input_hit(&world, &state, field, [200.0 - long + 1.0, 136.0]).expect("the field is laid out");
    assert_eq!(
        second.offset, 2,
        "a press just inside the long line lands after the break"
    );
}

/// Focus `field` with its caret seated after `before`.
fn focus_after(world: &mut World, entity: Entity, field: Entity, before: &str) {
    with_canvas_mut(world, entity, |world, state| {
        state.focused_node = Some(field);
        world
            .get_component_mut::<UIControlState>(field)
            .expect("field is live")
            .text_field
            .get_or_insert_with(TextFieldState::default)
            .seat_after(before);
    });
}

const CONTENT: acacia_core::Rect = acacia_core::Rect {
    x: 0.0,
    y: 0.0,
    width: 200.0,
    height: 60.0,
};

/// A focused textarea holding more lines than its box shows scrolls down just
/// far enough that the caret's line ends on the box's bottom edge, and not at
/// all while the caret is on a line the box shows from the top; the caret and
/// a press read the scrolled lines.
#[test]
fn a_focused_textarea_scrolls_down_to_the_line_its_caret_is_on() {
    let value = "1\n2\n3\n4\n5";
    let (mut world, entity, field) = holding(r#"<textarea id="f"></textarea>"#, 0.0, "left", value);
    focus_after(&mut world, entity, field, value);
    let state = canvas(&world, entity);
    assert_eq!(
        field_scroll(UIWorldViews::new(&world).tree(&state), &state, field, &CONTENT),
        [0.0, 60.0],
        "five 24px lines end 60px below a 60px box"
    );
    let caret = text_input_caret_rect(&world, &state, field).expect("a laid out field has a caret");
    assert_eq!(
        caret.y + caret.height,
        60.0,
        "the caret's line ends on the box's bottom"
    );
    let hit = text_input_hit(&world, &state, field, [1.0, 59.0]).expect("the field is laid out");
    assert_eq!(hit.offset, 8, "a press low in the box lands on the last line");
    drop(state);

    focus_after(&mut world, entity, field, "1\n2");
    {
        let state = canvas(&world, entity);
        assert_eq!(
            field_scroll(UIWorldViews::new(&world).tree(&state), &state, field, &CONTENT),
            [0.0, 0.0],
            "the second line is in view from the top"
        );
    }
    focus_after(&mut world, entity, field, "1\n2\n3\n4");
    {
        let state = canvas(&world, entity);
        assert_eq!(
            field_scroll(UIWorldViews::new(&world).tree(&state), &state, field, &CONTENT),
            [0.0, 36.0]
        );
    }

    with_canvas_mut(&mut world, entity, |world, state| {
        state.focused_node = None;
        assert_eq!(
            field_scroll(UIWorldViews::new(world).tree(state), state, field, &CONTENT),
            [0.0, 0.0],
            "a field without focus shows its text from the start"
        );
    });
}

/// A field of one line scrolls across to keep its caret's right edge on the
/// box's, and never down, however tall its line.
#[test]
fn a_single_line_field_scrolls_across_only() {
    let value = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz";
    let (mut world, entity, field) = holding(r#"<input id="f">"#, 0.0, "left", value);
    focus_after(&mut world, entity, field, value);
    let state = canvas(&world, entity);
    let [across, down] = field_scroll(
        UIWorldViews::new(&world).tree(&state),
        &state,
        field,
        &acacia_core::Rect { height: 4.0, ..CONTENT },
    );
    assert!(across > 0.0, "the line is wider than the box");
    assert_eq!(down, 0.0);
    let caret = text_input_caret_rect(&world, &state, field).expect("a laid out field has a caret");
    assert!(
        (caret.x + caret.width - 200.0).abs() < 1e-3,
        "the caret ends on the right edge, at {}",
        caret.x + caret.width
    );
}

/// A text field shows its text in its content box, stretched to the line a
/// field of one line centres there when that line is taller; anything else
/// has no field clip.
#[test]
fn a_field_clips_its_text_to_its_content_box() {
    let html = r#"<style>
        html, body { width:100%; height:100%; margin:0; padding:0; position:relative; }
        #area { position:absolute; left:10px; top:10px; width:100px; height:40px; padding:5px;
                border:2px solid black; font-size:20px; line-height:24px; }
        #line { position:absolute; left:10px; top:100px; width:100px; height:10px; padding:2px;
                border-width:0; font-size:20px; line-height:24px; }
        #plain { position:absolute; left:10px; top:200px; width:100px; height:40px; }
        </style><textarea id="area"></textarea><input id="line"><div id="plain">x</div>"#;
    let (world, entity) = input_canvas(html, 300, 300);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let clip = |selector: &str| {
        let idx = node_index(&world, entity, selector);
        let node = view.taffy_node(idx).expect("laid out");
        let border = state.layout_rect(&world, idx).expect("laid out");
        field_clip_rect(view, &state.layout_tree, idx, node, border)
    };
    assert_eq!(
        clip("#area"),
        Some(acacia_core::Rect {
            x: 17.0,
            y: 17.0,
            width: 100.0,
            height: 40.0
        })
    );
    let line = clip("#line").expect("a text field clips its text");
    assert_eq!((line.x, line.width), (12.0, 100.0), "across, the content box");
    assert_eq!(line.y, 102.0 + (10.0f32 - 24.0) * 0.5, "the centred line's top");
    assert_eq!(line.height, 24.0, "the line, taller than the box");
    assert_eq!(clip("#plain"), None);
}

/// A focused field draws its selection only inside its clip: a line scrolled
/// out of it draws none and a line it cuts draws the part inside, while the
/// caret, which the scroll keeps in view, is drawn whole.
#[test]
fn a_field_draws_its_selection_inside_its_clip_and_its_caret_whole() {
    let value = "1\n2\n3\n4\n5";
    let (world, entity, field) = holding(r#"<textarea id="f"></textarea>"#, 0.0, "left", value);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let shaped = view.shaped_text(field).expect("field is shaped");
    let layout = crate::systems::controls::field_scroll::scrolled(&CONTENT, [0.0, 60.0]);
    let clip = acacia_core::Rect {
        x: 2.0,
        y: 0.0,
        width: 4.0,
        height: 50.0,
    };
    let paint = |selection: std::ops::Range<usize>, caret_shown: bool, clip: Option<acacia_core::Rect>| {
        let mut geo = crate::geometry_cache::NodeGeometry::default();
        let input = crate::systems::controls::TextInputPaintState {
            shaped: Some(shaped),
            display_shaped: Some(shaped),
            text: value,
            focused: true,
            caret: value.len(),
            caret_shown,
            selection,
            composition_range: None,
            clip,
        };
        crate::systems::controls::append_control_parts(&mut geo, view, field, &CONTENT, &layout, input, 1.0);
        geo.control_rects
            .iter()
            .map(|rect| (rect.position, rect.size))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        paint(0..value.len(), false, Some(clip)),
        [
            ([2.0, 0.0], [4.0, 12.0]),
            ([2.0, 12.0], [4.0, 24.0]),
            ([2.0, 36.0], [4.0, 14.0]),
        ],
        "the lines at -60, -36 and -12 to 60 cut to the clip"
    );
    assert_eq!(paint(0..value.len(), false, None).len(), 5, "no clip, every line");
    let caret = paint(value.len()..value.len(), true, Some(clip));
    assert_eq!(caret.len(), 1, "the caret is drawn: {caret:?}");
    assert_eq!(caret[0].0[1], 36.0, "on the last line, unclipped");
    assert_eq!(caret[0].1[1], 24.0);
}

#[test]
fn selection_only_field_edit_marks_paint_dirty_without_rewriting_text() {
    let (mut world, entity, field) = holding(r#"<input id="f">"#, 0.0, "left", "abc");
    with_canvas_mut(&mut world, entity, |world, state| {
        state.clear_dirty(world, field, acacia_ui_layout::DirtyFlags::all());

        let change =
            crate::systems::controls::field_edit::apply_op(world, state, field, acacia_text::TextFieldOp::SelectAll);
        assert!(change.value.is_none());
        assert!(change.selection_moved);
        assert!(
            UIWorldViews::new(world)
                .tree(state)
                .dirty(field)
                .contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY)
        );
    });
}
