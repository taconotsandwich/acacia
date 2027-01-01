//! Generated content laid out in its element's lines forms an inline box of
//! its own (CSS 2.1 §12.1): it takes its own edges and vertical alignment,
//! breaks across lines like any inline box, is drawn in its own colour, and
//! hits as its element.

use acacia_ui_style::PseudoElement;

use super::*;
use crate::systems::hit_test::hit_test_canvas_at;

/// A line `x<span id="tag">yz</span><span id="next">w</span>` whose
/// `#tag::before` holds `content` and is styled `before`.
fn line(content: &str, before: &str) -> (acacia_ecs::World, acacia_core::Entity) {
    input_canvas(
        &format!(
            "<style>
                html, body {{ margin: 0; }}
                #line {{ width: 300px; font-size: 16px; line-height: 20px; }}
                #tag::before {{ content: \"{content}\"; {before} }}
            </style>
            <div id=\"line\">x<span id=\"tag\">yz</span><span id=\"next\">w</span></div>"
        ),
        320,
        100,
    )
}

/// The border box of each line's fragment of `#tag::before`, in the space
/// `#tag`'s own box is in.
fn before_fragments(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Vec<acacia_core::Rect> {
    let state = canvas(world, entity);
    let tag = node_index(world, entity, "#tag");
    let owner = state.layout_rect(world, tag).expect("the span is laid out");
    state
        .inline_layout
        .generated_fragments(tag, PseudoElement::Before)
        .iter()
        .map(|fragment| {
            acacia_core::engine::rect(
                owner.x() + fragment.x(),
                owner.y() + fragment.y(),
                fragment.width(),
                fragment.height(),
            )
        })
        .collect()
}

fn next_rect(world: &acacia_ecs::World, entity: acacia_core::Entity) -> acacia_core::Rect {
    let next = node_index(world, entity, "#next");
    canvas(world, entity)
        .layout_rect(world, next)
        .expect("the span is laid out")
}

#[test]
fn generated_content_takes_its_own_margin_border_and_padding() {
    let (plain_world, plain_entity) = line("ab", "");
    let (world, entity) = line(
        "ab",
        "margin: 0 7px 0 3px; border-left: 2px solid black; padding: 4px 5px;",
    );
    let [plain] = before_fragments(&plain_world, plain_entity)[..] else {
        panic!("the plain box sits on one line");
    };
    let [edged] = before_fragments(&world, entity)[..] else {
        panic!("the edged box sits on one line");
    };
    assert_close(
        edged.width() - plain.width(),
        12.0,
        "the border and padding widen the box",
    );
    assert_close(
        edged.height() - plain.height(),
        8.0,
        "the padding reaches above and below its text",
    );
    assert_close(edged.x() - plain.x(), 3.0, "the start margin moves the box along");
    assert_close(
        next_rect(&world, entity).x() - next_rect(&plain_world, plain_entity).x(),
        22.0,
        "the text after the box moves past its margins, border and padding",
    );
}

#[test]
fn generated_content_breaks_across_lines_with_its_box_decoration_break() {
    let fragments = |decoration: &str| {
        let (world, entity) = input_canvas(
            &format!(
                "<style>
                    html, body {{ margin: 0; }}
                    #line {{ width: 80px; font-size: 16px; line-height: 20px; }}
                    #tag::before {{ content: \"aaaa bbbb\"; padding: 0 6px; box-decoration-break: {decoration}; }}
                </style>
                <div id=\"line\"><span id=\"tag\"></span></div>"
            ),
            320,
            100,
        );
        before_fragments(&world, entity)
    };
    let sliced = fragments("slice");
    let cloned = fragments("clone");
    assert_eq!(sliced.len(), 2, "the box breaks over two lines: {sliced:?}");
    assert_eq!(cloned.len(), 2, "the box breaks over two lines: {cloned:?}");
    for (sliced, cloned) in sliced.iter().zip(&cloned) {
        assert_close(
            cloned.width() - sliced.width(),
            6.0,
            "a cloned fragment has both edges, a sliced one only the edge on its line",
        );
    }
    assert!(
        sliced[1].y() > sliced[0].y(),
        "the second fragment is on the next line: {sliced:?}"
    );
}

#[test]
fn generated_content_aligns_its_own_box_vertically() {
    let raised = |align: &str| {
        let (world, entity) = line("ab", &format!("vertical-align: {align};"));
        let [fragment] = before_fragments(&world, entity)[..] else {
            panic!("the box sits on one line");
        };
        fragment.y() - next_rect(&world, entity).y()
    };
    assert_close(raised("baseline"), 0.0, "a baseline box shares its line's text top");
    assert_close(raised("6px"), -6.0, "a raised box rises with its text");
}

#[test]
fn a_point_on_generated_content_hits_its_element() {
    let (world, entity) = line("ab", "padding-left: 20px;");
    let state = canvas(&world, entity);
    let tag = node_index(&world, entity, "#tag");
    let [fragment] = before_fragments(&world, entity)[..] else {
        panic!("the box sits on one line");
    };
    let in_padding = [fragment.x() + 10.0, fragment.y() + fragment.height() * 0.5];
    assert_eq!(hit_test_canvas_at(&world, &state, in_padding), Some(tag));

    let (world, entity) = line("ab", "padding-left: 20px; pointer-events: none;");
    let state = canvas(&world, entity);
    assert_ne!(
        hit_test_canvas_at(&world, &state, in_padding),
        Some(node_index(&world, entity, "#tag")),
        "a box that takes no pointer events is passed through"
    );
}

#[test]
fn generated_content_is_drawn_in_its_own_colour() {
    let (world, entity) = input_canvas(
        "<style>
            html, body { margin: 0; }
            #line { width: 300px; font-size: 16px; line-height: 20px; color: #0000ff; }
            #line::before { content: \"ab\"; color: #ff0000; }
            #line::after { content: \"c\"; }
        </style>
        <div id=\"line\">xy</div>",
        320,
        100,
    );
    let line = node_index(&world, entity, "#line");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let shaped = view.shaped_text(line).expect("the line's boxes shape as its own");
    let red = acacia_core::Color::new(1.0, 0.0, 0.0, 1.0);
    let blue = state.style(&world, line).color;
    let colours: Vec<_> = shaped
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .map(|glyph| {
            glyph
                .metadata
                .checked_sub(1)
                .and_then(|index| shaped.ranges.get(index))
                .and_then(|class| class.color)
                .unwrap_or(blue)
        })
        .collect();
    assert_eq!(
        colours,
        [red, red, blue],
        "`::before` in its own colour, and an `::after` that sets none in the element's"
    );
    let text = view.children(line)[0];
    assert!(
        view.shaped_text(text).expect("the text shapes").ranges.is_empty(),
        "the element's text is its own colour"
    );
}
