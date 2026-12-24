use super::*;
use acacia_core::{Entity, Rect};
use acacia_ui_style::{
    AlignContent, BorderStyle, BoxSizing, ComputedStyle, Display, FlexDirection, FlexWrap, GridAutoFlow, GridLine,
    LengthPercentage, LengthPercentageAuto, Overflow, Position, Sides, TrackBreadth, TrackComponent, TrackSize,
};

trait TestTreeExt {
    fn add_test_node(&mut self, style: impl Into<LayoutStyle>, dom_index: u32) -> taffy::NodeId;
}

impl TestTreeExt for LayoutTree {
    fn add_test_node(&mut self, style: impl Into<LayoutStyle>, dom_index: u32) -> taffy::NodeId {
        let entity = Entity::new(dom_index, 1);
        if self.contains(entity_to_node_id(entity)) {
            self.add_anonymous_node(style, entity)
        } else {
            self.add_node(style, entity)
        }
    }
}

include!("auto_placement.rs");
include!("box_sizing.rs");
include!("gaps.rs");
include!("implicit_tracks.rs");
include!("rich_tracks.rs");
include!("overflow.rs");
include!("fractional.rs");
include!("containing_blocks.rs");
include!("edges.rs");
include!("tables.rs");
include!("margins.rs");
include!("inline.rs");
include!("anchored.rs");
include!("horizontal_features.rs");
include!("intrinsic_limits.rs");

#[test]
fn basic_flex_column_layout() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(400.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let child_a_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    let child_a = tree.add_test_node(computed_to_taffy(&child_a_style), 1);

    let child_b_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(150.0),
        ..Default::default()
    };
    let child_b = tree.add_test_node(computed_to_taffy(&child_b_style), 2);

    tree.add_child(container, child_a);
    tree.add_child(container, child_b);
    tree.compute(800.0, 600.0);

    let la = tree.layout(child_a);
    let lb = tree.layout(child_b);

    assert!((la.y - 0.0).abs() < 0.01, "child_a should be at top");
    assert!(
        (lb.y - 100.0).abs() < 0.01,
        "child_b should be below child_a at y=100, got {}",
        lb.y
    );
    assert!(
        (la.width - 200.0).abs() < 0.01,
        "child_a should stretch to container width"
    );
}

#[test]
fn flex_column_percent_child_fills_parent() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(400.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let child_style = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let child = tree.add_test_node(computed_to_taffy(&child_style), 1);
    tree.add_child(container, child);

    tree.compute(800.0, 600.0);

    let layout = tree.layout(child);
    assert!((layout.width - 200.0).abs() < 0.01);
    assert!((layout.height - 400.0).abs() < 0.01);
}

#[test]
fn absolute_child_uses_insets_without_consuming_flex_space() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let mut absolute_style = ComputedStyle {
        position: Position::Absolute,
        width: LengthPercentageAuto::Px(50.0),
        height: LengthPercentageAuto::Px(40.0),
        ..Default::default()
    };
    absolute_style.inset.left = LengthPercentageAuto::Px(25.0);
    absolute_style.inset.top = LengthPercentageAuto::Px(30.0);
    let absolute = tree.add_test_node(computed_to_taffy(&absolute_style), 1);

    let flow_style = ComputedStyle {
        height: LengthPercentageAuto::Px(20.0),
        ..Default::default()
    };
    let flow = tree.add_test_node(computed_to_taffy(&flow_style), 2);

    tree.add_child(container, absolute);
    tree.add_child(container, flow);
    tree.compute(800.0, 600.0);

    let absolute_layout = tree.layout(absolute);
    let flow_layout = tree.layout(flow);

    assert!((absolute_layout.x - 25.0).abs() < 0.01);
    assert!((absolute_layout.y - 30.0).abs() < 0.01);
    assert!((flow_layout.y - 0.0).abs() < 0.01);
}

#[test]
fn nested_percent_flex_column_child_fills_parent() {
    let mut tree = LayoutTree::new();

    let root_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(400.0),
        ..Default::default()
    };
    let root = tree.add_test_node(computed_to_taffy(&root_style), 0);

    let body_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let body = tree.add_test_node(computed_to_taffy(&body_style), 1);
    tree.add_child(root, body);

    let child_style = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let child = tree.add_test_node(computed_to_taffy(&child_style), 2);
    tree.add_child(body, child);

    tree.compute(800.0, 600.0);

    let layout = tree.layout(child);
    assert!((layout.width - 200.0).abs() < 0.01);
    assert!((layout.height - 400.0).abs() < 0.01);
}

#[test]
fn browser_document_shell_percent_child_fills_parent() {
    let mut tree = LayoutTree::new();

    let root_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let root = tree.add_test_node(computed_to_taffy(&root_style), 0);

    let html_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let html = tree.add_test_node(computed_to_taffy(&html_style), 1);
    tree.add_child(root, html);

    let body_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let body = tree.add_test_node(computed_to_taffy(&body_style), 2);
    tree.add_child(html, body);

    let game_style = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let game = tree.add_test_node(computed_to_taffy(&game_style), 3);
    tree.add_child(body, game);

    tree.compute(200.0, 400.0);

    let layout = tree.layout(game);
    assert!((layout.width - 200.0).abs() < 0.01);
    assert!((layout.height - 400.0).abs() < 0.01);
}

#[test]
fn percent_flex_child_fills_after_hidden_siblings() {
    let mut tree = LayoutTree::new();

    let body_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(400.0),
        ..Default::default()
    };
    let body = tree.add_test_node(computed_to_taffy(&body_style), 0);

    let hidden_style = ComputedStyle {
        display: Display::None,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let hidden_a = tree.add_test_node(computed_to_taffy(&hidden_style), 1);
    let hidden_b = tree.add_test_node(computed_to_taffy(&hidden_style), 2);
    tree.add_child(body, hidden_a);
    tree.add_child(body, hidden_b);

    let game_style = ComputedStyle {
        display: Display::Flex,
        width: LengthPercentageAuto::Percent(100.0),
        height: LengthPercentageAuto::Percent(100.0),
        ..Default::default()
    };
    let game = tree.add_test_node(computed_to_taffy(&game_style), 3);
    tree.add_child(body, game);

    tree.compute(800.0, 600.0);

    let layout = tree.layout(game);
    assert!((layout.width - 200.0).abs() < 0.01);
    assert!((layout.height - 400.0).abs() < 0.01);
}

#[test]
fn flex_wrap_line_count() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        width: LengthPercentageAuto::Px(200.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let child_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(50.0),
        ..Default::default()
    };

    let mut children = Vec::new();
    for i in 0..3u32 {
        let child = tree.add_test_node(computed_to_taffy(&child_style), i + 1);
        tree.add_child(container, child);
        children.push(child);
    }

    tree.compute(800.0, 600.0);

    let l0 = tree.layout(children[0]);
    let l1 = tree.layout(children[1]);
    let l2 = tree.layout(children[2]);

    assert!((l0.y - 0.0).abs() < 0.01, "child 0 on first line");
    assert!((l1.y - 0.0).abs() < 0.01, "child 1 on first line");
    // align-content defaults to stretch, so 2 lines split the 200px container evenly
    assert!(l2.y > l0.y + 0.01, "child 2 should wrap to second line, got y={}", l2.y);
    assert!(
        (l0.x - 0.0).abs() < 0.01 && (l1.x - 100.0).abs() < 0.01,
        "first line: child 0 at x=0, child 1 at x=100"
    );
}

#[test]
fn grid_fr_distribution() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Grid,
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(100.0),
        grid_template_columns: vec![
            TrackSize::single(TrackBreadth::Fr(1.0)),
            TrackSize::single(TrackBreadth::Fr(2.0)),
        ]
        .into_iter()
        .map(TrackComponent::Single)
        .collect(),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let child_a = tree.add_test_node(taffy::Style::default(), 1);
    let child_b = tree.add_test_node(taffy::Style::default(), 2);

    tree.add_child(container, child_a);
    tree.add_child(container, child_b);
    tree.compute(800.0, 600.0);

    let la = tree.layout(child_a);
    let lb = tree.layout(child_b);

    assert!(
        (la.width - 100.0).abs() < 1.0,
        "1fr column should be ~100px, got {}",
        la.width
    );
    assert!(
        (lb.width - 200.0).abs() < 1.0,
        "2fr column should be ~200px, got {}",
        lb.width
    );
}

#[test]
fn display_none_exclusion() {
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    let visible_child_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(50.0),
        height: LengthPercentageAuto::Px(50.0),
        ..Default::default()
    };
    let child_a = tree.add_test_node(computed_to_taffy(&visible_child_style), 1);

    let hidden_child_style = ComputedStyle {
        display: Display::None,
        width: LengthPercentageAuto::Px(50.0),
        height: LengthPercentageAuto::Px(50.0),
        ..Default::default()
    };
    let child_b = tree.add_test_node(computed_to_taffy(&hidden_child_style), 2);

    let child_c = tree.add_test_node(computed_to_taffy(&visible_child_style), 3);

    tree.add_child(container, child_a);
    tree.add_child(container, child_b);
    tree.add_child(container, child_c);
    tree.compute(800.0, 600.0);

    let lb = tree.layout(child_b);
    assert!(
        lb.width.abs() < 0.01 && lb.height.abs() < 0.01,
        "display:none child should have zero size, got {}x{}",
        lb.width,
        lb.height
    );

    let lc = tree.layout(child_c);
    assert!(
        (lc.x - 50.0).abs() < 0.01,
        "child_c should be at x=50 (skipping hidden child), got {}",
        lc.x
    );
}

#[test]
fn dirty_flags_tracking() {
    let mut tree = LayoutTree::new();
    let node = tree.add_test_node(taffy::Style::default(), 0);

    assert!(tree.is_dirty(node, DirtyFlags::STYLE_DIRTY));
    assert!(tree.is_dirty(node, DirtyFlags::LAYOUT_DIRTY));

    tree.clear_dirty(node);
    assert!(!tree.is_dirty(node, DirtyFlags::STYLE_DIRTY));

    tree.mark_dirty(node, DirtyFlags::PAINT_DIRTY);
    assert!(tree.is_dirty(node, DirtyFlags::PAINT_DIRTY));
    assert!(!tree.is_dirty(node, DirtyFlags::STYLE_DIRTY));
}

#[test]
fn a_node_marked_for_layout_is_measured_again_and_one_left_alone_keeps_its_size() {
    let mut tree = LayoutTree::new();
    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(80.0),
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);
    let leaf = tree.add_test_node(computed_to_taffy(&ComputedStyle::default()), 7);
    tree.add_child(container, leaf);
    let pass = |tree: &mut LayoutTree, content_height: f32| {
        tree.compute_with_measure(800.0, 600.0, |_known, _available, _id, data, _style| {
            let is_leaf = data.is_some_and(|data| data.entity.index() == 7);
            taffy::Size {
                width: 0.0,
                height: if is_leaf { content_height } else { 0.0 },
            }
        });
    };
    pass(&mut tree, 10.0);
    assert_eq!(tree.layout(leaf).height, 10.0);

    // The leaf's content grew and nothing said so: the pass keeps its size.
    pass(&mut tree, 30.0);
    assert_eq!(tree.layout(leaf).height, 10.0);

    tree.mark_dirty(leaf, DirtyFlags::LAYOUT_DIRTY);
    pass(&mut tree, 30.0);
    assert_eq!(tree.layout(leaf).height, 30.0);
    assert_eq!(tree.layout(container).height, 30.0);
}

#[test]
fn measure_fn_sizes_leaf_at_constrained_width() {
    // A measure-leaf inside a fixed-width container is probed at the
    // container's content width; the closure can read the per-node context
    // (`dom_index`) and return a height that grows as the width shrinks,
    // modelling text wrapping.
    let mut tree = LayoutTree::new();

    let container_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(80.0),
        height: LengthPercentageAuto::Auto,
        ..Default::default()
    };
    let container = tree.add_test_node(computed_to_taffy(&container_style), 0);

    // Leaf has no intrinsic size; it relies entirely on the measure fn.
    let leaf_style = ComputedStyle {
        width: LengthPercentageAuto::Auto,
        height: LengthPercentageAuto::Auto,
        ..Default::default()
    };
    let leaf = tree.add_test_node(computed_to_taffy(&leaf_style), 7);
    tree.add_child(container, leaf);

    // Pretend the leaf's "content" needs 200px on one line; given a width
    // of W it wraps to ceil(200 / W) lines of 10px each.
    tree.compute_with_measure(800.0, 600.0, |_known, available, _id, ctx, _style| {
        let dom_index = ctx.map(|c| c.entity.index()).unwrap_or(0);
        if dom_index != 7 {
            return taffy::Size::ZERO;
        }
        let w = match available.width {
            taffy::AvailableSpace::Definite(w) => w,
            _ => 200.0,
        };
        let lines = (200.0f32 / w.max(1.0)).ceil().max(1.0);
        taffy::Size {
            width: w.min(200.0),
            height: lines * 10.0,
        }
    });

    let layout = tree.layout(leaf);
    // 80px container => 200/80 = 2.5 => 3 lines => 30px tall.
    assert!(
        (layout.height - 30.0).abs() < 0.01,
        "leaf should wrap to 3 lines at 80px width, got height {}",
        layout.height
    );
    assert!(
        layout.width <= 80.0 + 0.01,
        "leaf width should be constrained to the container, got {}",
        layout.width
    );
}

#[test]
fn taffy_resolves_mixed_length_percentage_calc_expressions_on_layout() {
    use acacia_ui_style::CustomProperties;
    use acacia_ui_style::parser::parse_inline_style;
    use acacia_ui_style::units;

    let mut parent_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        width: LengthPercentageAuto::Px(400.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    for decl in parse_inline_style("padding-left: calc(10% + 4px);") {
        decl.value
            .apply_to_style(&CustomProperties::none(), &units::Context::default(), &mut parent_style)
            .unwrap();
    }

    let mut child_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(30.0),
        ..Default::default()
    };
    for decl in parse_inline_style("width: calc(100% - 20px); max-width: min(50%, 150px);") {
        decl.value
            .apply_to_style(&CustomProperties::none(), &units::Context::default(), &mut child_style)
            .unwrap();
    }

    let mut tree = LayoutTree::new();
    let parent = tree.add_test_node(computed_to_taffy(&parent_style), 0);
    let child = tree.add_test_node(computed_to_taffy(&child_style), 1);
    tree.add_child(parent, child);
    tree.compute(800.0, 600.0);

    let child_rect = tree.layout(child);
    // Padding percentages resolve against the containing block (800px) -> 80 + 4 = 84px.
    // Child percentages resolve against parent's 400px content box:
    // calc(100% - 20px) = 380px, clamped by min(50%, 150px) = 150px.
    assert!((child_rect.x - 84.0).abs() < 0.01, "x={}", child_rect.x);
    assert!((child_rect.width - 150.0).abs() < 0.01, "width={}", child_rect.width);

    // Without max-width clamp, child spans calc(100% - 20px) = 380px.
    child_style.max_width = LengthPercentageAuto::None;
    tree.set_style(child, computed_to_taffy(&child_style));
    tree.compute(800.0, 600.0);
    let child_rect = tree.layout(child);
    assert!(
        (child_rect.width - 380.0).abs() < 0.01,
        "unclamped width={}",
        child_rect.width
    );
}

#[test]
fn converts_full_css_display_modes() {
    for (css, expected_display) in [
        (Display::Block, taffy::Display::Block),
        (Display::Inline, taffy::Display::Block),
        (Display::ListItem, taffy::Display::Block),
        (Display::Flex, taffy::Display::Flex),
        (Display::InlineFlex, taffy::Display::Flex),
        (Display::Grid, taffy::Display::Grid),
        (Display::InlineGrid, taffy::Display::Grid),
        (Display::FlowRoot, taffy::Display::FlowRoot),
        (Display::InlineBlock, taffy::Display::FlowRoot),
        (Display::Table, taffy::Display::FlowRoot),
        (Display::InlineTable, taffy::Display::FlowRoot),
        (Display::TableCell, taffy::Display::FlowRoot),
        (Display::TableRow, taffy::Display::Flex),
        (Display::None, taffy::Display::None),
        (Display::Contents, taffy::Display::None),
    ] {
        let converted = computed_to_taffy(&ComputedStyle {
            display: css,
            ..Default::default()
        });
        assert_eq!(converted.display, expected_display, "for {css:?}");
    }
    let table_row = computed_to_taffy(&ComputedStyle {
        display: Display::TableRow,
        flex_direction: FlexDirection::Column,
        ..Default::default()
    });
    assert_eq!(table_row.flex_direction, taffy::FlexDirection::Row);
}

#[test]
fn block_normal_flow_collapses_margins_while_flow_root_isolates_bfc_and_floats() {
    use acacia_ui_style::{Clear, Float};

    // Adjacent + parent-child + empty block margin collapsing under default `align-content: normal`.
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    let wrapper = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            ..Default::default()
        }),
        1,
    );
    let first = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            height: LengthPercentageAuto::Px(20.0),
            margin: Sides {
                top: LengthPercentageAuto::Px(15.0),
                bottom: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        2,
    );
    let empty = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            margin: Sides {
                top: LengthPercentageAuto::Px(10.0),
                bottom: LengthPercentageAuto::Px(30.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        3,
    );
    let second = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            height: LengthPercentageAuto::Px(20.0),
            margin: Sides {
                top: LengthPercentageAuto::Px(25.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        4,
    );
    tree.set_children(wrapper, &[first, empty, second]);
    tree.set_children(root, &[wrapper]);
    tree.compute(200.0, 200.0);

    // Parent-child top margin (15) propagates through wrapper, leaving `first` at y = 0 inside wrapper.
    assert!(
        (tree.layout(first).y - 0.0).abs() < 0.01,
        "first={:?}",
        tree.layout(first)
    );
    // Margins 20 (first.bottom), 10/30 (empty), and 25 (second.top) collapse to max = 30 -> second at 20 + 30 = 50.
    assert!(
        (tree.layout(second).y - 50.0).abs() < 0.01,
        "second={:?}",
        tree.layout(second)
    );

    // `display: flow-root` prevents parent-child margin collapse and encloses floats.
    let mut flow_tree = LayoutTree::new();
    let outer = flow_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    let bfc = flow_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::FlowRoot,
            ..Default::default()
        }),
        1,
    );
    let float_child = flow_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            float: Float::Left,
            width: LengthPercentageAuto::Px(60.0),
            height: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
        2,
    );
    let cleared = flow_tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            clear: Clear::Left,
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        3,
    );
    flow_tree.set_children(bfc, &[float_child, cleared]);
    flow_tree.set_children(outer, &[bfc]);
    flow_tree.compute(200.0, 200.0);

    assert!((flow_tree.layout(float_child).x - 0.0).abs() < 0.01);
    assert!(
        (flow_tree.layout(cleared).y - 50.0).abs() < 0.01,
        "cleared={:?}",
        flow_tree.layout(cleared)
    );
    assert!(
        (flow_tree.layout(bfc).height - 70.0).abs() < 0.01,
        "bfc={:?}",
        flow_tree.layout(bfc)
    );
}

#[test]
fn first_baseline_aligns_flex_items_when_align_items_is_baseline() {
    let mut tree = LayoutTree::new();
    let row = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: acacia_ui_style::AlignItems::Baseline,
            width: LengthPercentageAuto::Px(300.0),
            height: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        }),
        0,
    );
    let tall = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            width: LengthPercentageAuto::Px(60.0),
            height: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
        1,
    );
    let short = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            width: LengthPercentageAuto::Px(60.0),
            height: LengthPercentageAuto::Px(30.0),
            ..Default::default()
        }),
        2,
    );
    tree.set_explicit_baseline(tall, Some(38.0));
    tree.set_explicit_baseline(short, Some(14.0));
    tree.set_children(row, &[tall, short]);
    tree.compute(300.0, 100.0);

    // Tall baseline sits at y = 38; short's baseline (14 inside short) shifts down by 24 to y = 38.
    assert!((tree.layout(tall).y - 0.0).abs() < 0.01, "tall={:?}", tree.layout(tall));
    assert!(
        (tree.layout(short).y - 24.0).abs() < 0.01,
        "short={:?}",
        tree.layout(short)
    );
    assert_eq!(tree.resolved_baseline(tall), Some(38.0));
    assert_eq!(tree.resolved_baseline(short), Some(14.0));
}

fn apply_inline_css(style: &mut ComputedStyle, css: &str) {
    use acacia_ui_style::CustomProperties;
    use acacia_ui_style::parser::parse_inline_style;
    use acacia_ui_style::units;

    for decl in parse_inline_style(css) {
        decl.value
            .apply_to_style(&CustomProperties::none(), &units::Context::default(), style)
            .unwrap();
    }
}

#[test]
fn mixed_calc_flex_row_and_column_flex_basis() {
    let mut tree = LayoutTree::new();

    let mut col_style = ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let mut item_style = ComputedStyle {
        display: Display::Block,
        width: LengthPercentageAuto::Px(50.0),
        height: LengthPercentageAuto::Px(10.0),
        ..Default::default()
    };
    apply_inline_css(&mut item_style, "flex-basis: calc(50% - 20px);");

    let col = tree.add_test_node(computed_to_taffy(&col_style), 0);
    let col_item = tree.add_test_node(computed_to_taffy(&item_style), 1);
    tree.add_child(col, col_item);
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).height - 80.0).abs() < 0.01);

    col_style.flex_direction = FlexDirection::Row;
    tree.set_style(col, computed_to_taffy(&col_style));
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).width - 130.0).abs() < 0.01);

    // Column container with auto height has an indefinite main axis: calc(% - px) flex-basis becomes auto.
    col_style.flex_direction = FlexDirection::Column;
    col_style.height = LengthPercentageAuto::Auto;
    tree.set_style(col, computed_to_taffy(&col_style));
    item_style.height = LengthPercentageAuto::Px(24.0);
    tree.set_style(col_item, computed_to_taffy(&item_style));
    tree.compute(800.0, 600.0);
    assert!((tree.layout(col_item).height - 24.0).abs() < 0.01);
}

#[test]
fn mixed_calc_auto_width_block_uses_definite_available_width() {
    let mut tree = LayoutTree::new();
    let root = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            ..Default::default()
        }),
        0,
    );
    let block = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            margin: Sides {
                left: LengthPercentageAuto::Px(20.0),
                right: LengthPercentageAuto::Px(20.0),
                ..Sides::all(LengthPercentageAuto::Px(0.0))
            },
            ..Default::default()
        }),
        1,
    );
    let mut child_style = ComputedStyle {
        display: Display::Block,
        height: LengthPercentageAuto::Px(16.0),
        ..Default::default()
    };
    apply_inline_css(&mut child_style, "width: calc(50% - 10px);");
    let child = tree.add_test_node(computed_to_taffy(&child_style), 2);
    tree.add_child(root, block);
    tree.add_child(block, child);
    tree.compute(400.0, 300.0);

    // Block inner width = 400 - 20 - 20 = 360 -> 50% - 10 = 170.
    assert!((tree.layout(child).width - 170.0).abs() < 0.01);
}

#[test]
fn mixed_calc_grid_fit_content_and_gap() {
    let mut tree = LayoutTree::new();
    let mut grid_style = ComputedStyle {
        display: Display::Grid,
        align_content: AlignContent::Start,
        box_sizing: BoxSizing::BorderBox,
        width: LengthPercentageAuto::Px(400.0),
        height: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    apply_inline_css(
        &mut grid_style,
        "column-gap: calc(10% + 10px); row-gap: calc(25% - 10px); \
         grid-template-columns: fit-content(calc(50% - 50px)) 1fr;",
    );
    let grid = tree.add_test_node(computed_to_taffy(&grid_style), 0);

    // Flex wrapper holding two 110px boxes -> min-content = 110px, max-content = 220px,
    // clamped by fit-content(150px) to 150px.
    let c1 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            flex_wrap: FlexWrap::Wrap,
            ..Default::default()
        }),
        1,
    );
    for idx in 0..2 {
        let piece = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(110.0),
                height: LengthPercentageAuto::Px(10.0),
                ..Default::default()
            }),
            2 + idx,
        );
        tree.add_child(c1, piece);
    }
    let c2 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        4,
    );
    let r2 = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(40.0),
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        5,
    );
    tree.set_children(grid, &[c1, c2, r2]);
    tree.compute(800.0, 600.0);

    assert!((tree.layout(c1).width - 150.0).abs() < 0.01, "c1={:?}", tree.layout(c1));
    assert!((tree.layout(c2).x - 200.0).abs() < 0.01, "c2={:?}", tree.layout(c2));
    assert!((tree.layout(r2).y - 60.0).abs() < 0.01, "r2={:?}", tree.layout(r2));
}

#[test]
fn mixed_calc_oof_absolute_uses_containing_block_positioning_area() {
    let mut tree = LayoutTree::new();
    let parent = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            position: Position::Relative,
            box_sizing: BoxSizing::BorderBox,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    let mut abs_style = ComputedStyle {
        position: Position::Absolute,
        ..Default::default()
    };
    apply_inline_css(
        &mut abs_style,
        "left: calc(10% + 10px); top: calc(25% + 5px); \
         width: calc(50% - 40px); height: calc(50% - 20px);",
    );
    let abs = tree.add_test_node(computed_to_taffy(&abs_style), 1);
    tree.add_child(parent, abs);
    tree.compute(800.0, 600.0);

    let r = tree.layout(abs);
    assert!((r.x - 50.0).abs() < 0.01, "x={}", r.x);
    assert!((r.y - 55.0).abs() < 0.01, "y={}", r.y);
    assert!((r.width - 160.0).abs() < 0.01, "width={}", r.width);
    assert!((r.height - 80.0).abs() < 0.01, "height={}", r.height);
}

#[test]
fn layout_style_deref_mut_override_drops_calc_for_mutated_field_only() {
    let mut tree = LayoutTree::new();
    let parent = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Flex,
            box_sizing: BoxSizing::BorderBox,
            width: LengthPercentageAuto::Px(400.0),
            height: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        }),
        0,
    );
    let mut child_css = ComputedStyle {
        display: Display::Block,
        ..Default::default()
    };
    apply_inline_css(&mut child_css, "width: calc(50% + 10px); height: calc(50% + 10px);");
    let mut child_style = computed_to_taffy(&child_css);
    child_style.size.width = taffy::Dimension::length(77.0);

    let child = tree.add_test_node(child_style, 1);
    tree.add_child(parent, child);
    tree.compute(800.0, 600.0);

    let r = tree.layout(child);
    assert!((r.width - 77.0).abs() < 0.01, "width={}", r.width);
    assert!((r.height - 110.0).abs() < 0.01, "height={}", r.height);
}

#[test]
fn entity_keyed_layout_tree_encodes_entities_and_separates_anonymous_nodes() {
    let mut tree = LayoutTree::new();
    let entity = Entity::new(42, 3);
    let node = tree.add_node(taffy::Style::default(), entity);
    assert_eq!(node, entity_to_node_id(entity));
    assert_eq!(node_id_to_entity(node), entity);
    assert_eq!(tree.node_data(node).entity, entity);
    assert!(tree.contains(node));

    let anon = tree.add_anonymous_node(taffy::Style::default(), entity);
    assert_ne!(anon, node);
    assert_eq!(node_id_to_entity(anon).generation(), 0);
    assert_eq!(tree.node_data(anon).entity, entity);

    tree.remove_node(node);
    assert!(!tree.contains(node));
    assert!(tree.contains(anon));
}

#[test]
#[should_panic(expected = "stale layout node id")]
fn removed_entity_layout_node_panics_on_access() {
    let mut tree = LayoutTree::new();
    let node = tree.add_node(taffy::Style::default(), Entity::new(1, 1));
    tree.remove_node(node);
    let _ = tree.layout(node);
}
