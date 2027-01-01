//! Generated content laid out in its element's lines paints the inline box
//! it forms: its background on each line's fragment, and its edges cut like
//! any inline box's (CSS Fragmentation 3 §5.4).

use acacia_ui_style::PseudoElement;

use super::*;

fn wrapping_before(before: &str) -> (acacia_ecs::World, acacia_core::Entity) {
    input_canvas(
        &format!(
            r#"<style>
                html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}
                body {{ flex-direction: column; }}
                #mixed {{ display: block; width: 110px; font-size: 18px; line-height: 22px; }}
                #tag::before {{ content: "middle words wrap across lines"; {before} }}
            </style>
            <div id="mixed">before <span id="tag"></span> after</div>"#
        ),
        320,
        240,
    )
}

#[test]
fn generated_content_paints_its_background_on_each_fragment_of_its_box() {
    let (mut world, entity) = wrapping_before("background-color: #00ff00;");
    let tag = node_index(&world, entity, "#tag");
    let fragments: Vec<acacia_core::Rect> = {
        let state = canvas(&world, entity);
        let owner = state.layout_rect(&world, tag).unwrap();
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
    };
    assert!(fragments.len() > 1, "the box breaks over lines: {fragments:?}");

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    let green_rects: Vec<_> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[0] < 0.1 && rect.color[1] > 0.9 && rect.color[2] < 0.1)
        .collect();
    assert_eq!(green_rects.len(), fragments.len());
    for fragment in fragments {
        assert!(
            green_rects.iter().any(|rect| {
                (rect.position[0] - fragment.x()).abs() <= 0.5
                    && (rect.position[1] - fragment.y()).abs() <= 0.5
                    && (rect.size[0] - fragment.width()).abs() <= 0.5
                    && (rect.size[1] - fragment.height()).abs() <= 0.5
            }),
            "a background fills {fragment:?}"
        );
    }
}

#[test]
fn a_sliced_generated_box_has_its_start_edge_first_and_end_edge_last() {
    let (mut world, entity) = wrapping_before("border-left: 4px solid #ff0000; border-right: 6px solid #ff0000;");
    let tag = node_index(&world, entity, "#tag");
    let fragments = canvas(&world, entity)
        .inline_layout
        .generated_fragments(tag, PseudoElement::Before)
        .len();
    assert!(fragments > 2, "the box breaks over at least three lines: {fragments}");

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    let mut rings: Vec<_> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[0] > 0.9 && rect.color[1] < 0.1 && rect.border_widths.iter().any(|w| *w > 0.0))
        .collect();
    rings.sort_by(|a, b| a.position[1].total_cmp(&b.position[1]));
    let sides: Vec<[f32; 2]> = rings
        .iter()
        .map(|rect| [rect.border_widths[3], rect.border_widths[1]])
        .collect();
    assert_eq!(
        sides,
        [[4.0, 0.0], [0.0, 6.0]],
        "only the first and last lines have an edge"
    );
}
