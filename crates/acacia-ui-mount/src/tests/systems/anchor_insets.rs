//! `anchor()` in the insets of out-of-flow boxes, measured against the layout
//! that places their anchors.

use crate::test_support::systems::{canvas, input_canvas, node_index};

/// A page with a 300x200 containing block at (30, 20), `#a` a 60x30 anchor
/// named `--a` at (50, 40) in it, so at (80, 60) to (140, 90) on the canvas,
/// and `#p` a 10x10 absolute box after it, given `style`; the containing
/// block is given `block`.
fn page(block: &str, style: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; width: 400px; height: 300px; }}
#cb {{ position: absolute; left: 30px; top: 20px; width: 300px; height: 200px; {block} }}
#a {{ position: absolute; left: 50px; top: 40px; width: 60px; height: 30px; anchor-name: --a; }}
#p {{ position: absolute; width: 10px; height: 10px; {style} }}
</style></head><body><div id="cb"><div id="a"></div><div id="p"></div></div></body></html>"#
    )
}

/// The canvas box of `selector` once `html` is laid out, as x, y, width and
/// height.
fn laid_out(html: &str, selector: &str) -> [f32; 4] {
    let (world, entity) = input_canvas(html, 400, 300);
    let node = node_index(&world, entity, selector);
    let rect = canvas(&world, entity).layout_rect(node).expect("the box is laid out");
    [rect.x, rect.y, rect.width, rect.height]
}

/// Where `#p` lands on the canvas when given `style` beside the anchor.
fn placed(style: &str) -> [f32; 2] {
    let [x, y, ..] = laid_out(&page("", style), "#p");
    [x, y]
}

#[test]
fn an_anchor_function_puts_the_boxs_edge_on_the_anchors_edge() {
    assert_eq!(
        placed("left: anchor(--a right); top: anchor(--a bottom);"),
        [140.0, 90.0]
    );
    assert_eq!(placed("left: anchor(--a left); top: anchor(--a top);"), [80.0, 60.0]);
    // From the far edges, the box's right and bottom edges meet the anchor's
    // left and top.
    assert_eq!(
        placed("right: anchor(--a left); bottom: anchor(--a top);"),
        [70.0, 50.0]
    );
}

#[test]
fn center_a_percentage_inside_and_outside_measure_along_the_anchor() {
    assert_eq!(
        placed("left: anchor(--a center); top: anchor(--a center);"),
        [110.0, 75.0]
    );
    assert_eq!(placed("left: anchor(--a 25%); top: anchor(--a 100%);"), [95.0, 90.0]);
    assert_eq!(
        placed("left: anchor(--a inside); top: anchor(--a outside);"),
        [80.0, 90.0]
    );
    assert_eq!(
        placed("right: anchor(--a inside); bottom: anchor(--a outside);"),
        [130.0, 50.0]
    );
}

#[test]
fn start_and_end_follow_the_containing_blocks_direction() {
    let ltr = |style: &str| placed(style)[0];
    let rtl = |style: &str| laid_out(&page("direction: rtl;", style), "#p")[0];
    assert_eq!(ltr("left: anchor(--a start);"), 80.0);
    assert_eq!(ltr("left: anchor(--a end);"), 140.0);
    assert_eq!(rtl("left: anchor(--a start);"), 140.0);
    assert_eq!(rtl("left: anchor(--a end);"), 80.0);
    // A percentage runs from the start edge too.
    assert_eq!(rtl("left: anchor(--a 25%);"), 125.0);
    // `self-start` and `self-end` follow the box's own direction instead.
    assert_eq!(ltr("direction: rtl; left: anchor(--a self-start);"), 140.0);
    assert_eq!(rtl("direction: ltr; left: anchor(--a self-end);"), 140.0);
    // The block axis has no direction to follow.
    assert_eq!(placed("top: anchor(--a end);")[1], 90.0);
}

#[test]
fn an_anchor_function_reads_inside_math() {
    assert_eq!(placed("left: calc(anchor(--a center) - 5px);")[0], 105.0);
    assert_eq!(
        placed("left: max(anchor(--a left), 10%); top: min(anchor(--a bottom), 1.5 * anchor(--a top));"),
        [80.0, 80.0]
    );
    assert_eq!(placed("left: clamp(0px, anchor(--a right), 100px);")[0], 130.0);
}

#[test]
fn the_default_anchor_measures_as_the_named_one() {
    let named = placed("left: anchor(--a right); top: anchor(--a center);");
    assert_eq!(
        placed("position-anchor: --a; left: anchor(right); top: anchor(center);"),
        named
    );
}

#[test]
fn an_anchor_that_is_not_there_is_its_fallback() {
    assert_eq!(
        placed("left: anchor(--missing right, 25px); top: anchor(--missing bottom, 10%);"),
        [55.0, 40.0]
    );
    assert_eq!(placed("left: anchor(right, 4px);")[0], 34.0, "no default anchor");
    assert_eq!(
        placed("left: anchor(--a top, 15px);")[0],
        45.0,
        "a side on the other axis"
    );
}

#[test]
fn an_anchor_that_is_not_there_without_a_fallback_leaves_the_inset_auto() {
    // The box stays at its static position, the start of the containing
    // block, rather than the earlier `left`: the declaration won the cascade
    // and is invalid at computed-value time.
    assert_eq!(
        placed("left: 5px; left: anchor(--missing right); top: 7px;"),
        [30.0, 27.0]
    );
    assert_eq!(placed("left: anchor(--a top); top: 7px;"), [30.0, 27.0]);
}

#[test]
fn a_box_in_flow_measures_no_anchor() {
    assert_eq!(placed("position: relative; left: anchor(--a right, 12px);")[0], 42.0);
    assert_eq!(placed("position: relative; left: anchor(--a right);")[0], 30.0);
}

#[test]
fn a_box_anchors_only_to_what_is_laid_out_before_it() {
    let html = |anchor: &str| {
        format!(
            r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; width: 400px; height: 300px; }}
#cb {{ position: absolute; left: 30px; top: 20px; width: 300px; height: 200px; }}
#p {{ position: absolute; width: 10px; height: 10px; left: anchor(--late left, 3px); }}
#late {{ width: 20px; height: 20px; margin-left: 100px; anchor-name: --late; {anchor} }}
</style></head><body><div id="cb"><div id="p"></div><div id="late"></div></div></body></html>"#
        )
    };
    // An in-flow box is laid out before the positioned boxes of its block.
    assert_eq!(laid_out(&html(""), "#p")[0], 130.0);
    // A positioned one only before those after it in tree order.
    assert_eq!(laid_out(&html("position: absolute; left: 100px;"), "#p")[0], 33.0);
}

#[test]
fn of_two_anchors_with_one_name_the_last_is_measured() {
    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 400px; height: 300px; }
.anchor { position: absolute; top: 0; width: 20px; height: 20px; anchor-name: --a; }
#first { left: 10px; }
#second { left: 200px; }
#p { position: absolute; width: 10px; height: 10px; left: anchor(--a right); }
</style></head><body>
<div class="anchor" id="first"></div><div class="anchor" id="second"></div><div id="p"></div>
</body></html>"#;
    assert_eq!(laid_out(html, "#p")[0], 220.0);
}

/// A popover shown above `#opener`, spanning right from its left edge, so at
/// (100, 170) to (220, 200), holding `#arrow` given `arrow`. Returns where
/// the popover and the arrow land, as x and y.
fn popover_arrow(arrow: &str) -> [[f32; 2]; 2] {
    use crate::presentation::try_presentation_open_popup;

    let html = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; width: 400px; height: 300px; }}
#opener {{ position: absolute; left: 100px; top: 200px; width: 80px; height: 20px; anchor-name: --opener; }}
#tip {{
  position-anchor: --opener; position-area: top span-right; position-try-fallbacks: none;
  margin: 0; padding: 0; border: 0; width: 120px; height: 30px;
}}
#arrow {{ width: 12px; height: 6px; {arrow} }}
</style></head><body><div id="opener"></div><div id="tip" popover="manual"><div id="arrow"></div></div></body></html>"#
    );
    let (mut world, entity) = input_canvas(&html, 400, 300);
    let [tip, arrow] = ["#tip", "#arrow"].map(|selector| node_index(&world, entity, selector));
    let tip_id = canvas(&world, entity).element_handle("tip").unwrap();
    {
        let store = world.resource_mut::<crate::UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(try_presentation_open_popup(state, None, entity, tip_id, None).unwrap());
    }
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);

    let state = canvas(&world, entity);
    [tip, arrow].map(|node| {
        let rect = state.layout_rect(node).unwrap();
        [rect.x, rect.y]
    })
}

/// An absolute arrow's containing block is the popover, and the opener's
/// containing blocks never reach it: the opener is no acceptable anchor for
/// the arrow (CSS Anchor Positioning 1 § 2.3).
#[test]
fn an_absolute_arrow_in_a_popover_cannot_anchor_to_its_opener() {
    let [tip, arrow] = popover_arrow("position: absolute; top: 100%; left: calc(anchor(--opener center) - 6px);");
    assert_eq!(tip, [100.0, 170.0], "the popover spans right from its opener, above it");
    assert_eq!(
        arrow,
        [100.0, 200.0],
        "no fallback: `left` is `auto`, the static position"
    );
    let [_, arrow] = popover_arrow("position: absolute; top: 100%; left: calc(anchor(--opener center, 20px) - 6px);");
    assert_eq!(arrow, [114.0, 200.0], "the fallback");
}

/// A fixed arrow in the popover is placed in the viewport, as the opener is
/// in the initial containing block, and the opener is in a lower top layer:
/// the opener is an acceptable anchor (CSS Anchor Positioning 1 § 2.3).
#[test]
fn a_fixed_arrow_in_a_popover_points_at_the_centre_of_its_opener() {
    let [_, arrow] = popover_arrow(
        "position: fixed; left: calc(anchor(--opener center) - 6px); top: calc(anchor(--opener top) - 6px);",
    );
    assert_eq!(arrow, [134.0, 194.0]);
    assert_eq!(arrow[0] + 6.0, 140.0, "the arrow's centre is the opener's");
}

#[test]
fn an_anchored_box_follows_its_anchor_to_the_next_layout() {
    use crate::test_support::systems::settle_documents;

    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 400px; height: 300px; }
#a { position: absolute; left: 50px; top: 40px; width: 60px; height: 30px; anchor-name: --a; }
#a.moved { left: 200px; top: 100px; }
#p { position: fixed; width: 10px; height: 10px; left: anchor(--a right); top: anchor(--a bottom); }
</style></head><body><div id="a"></div><div id="p"></div></body></html>"#;
    let (mut world, entity) = input_canvas(html, 400, 300);
    let [a, p] = ["#a", "#p"].map(|selector| node_index(&world, entity, selector));
    let at = |world: &acacia_ecs::World| {
        let rect = canvas(world, entity).layout_rect(p).unwrap();
        [rect.x, rect.y]
    };
    assert_eq!(at(&world), [110.0, 70.0]);
    {
        let store = world.resource_mut::<crate::UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let a = state.identify(a);
        assert!(state.write_class(a, "moved", true).unwrap());
    }
    settle_documents(&mut world);
    assert_eq!(at(&world), [260.0, 130.0]);
}
