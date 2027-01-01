// CSS 2.1 §8.3.1 collapsing margins: which vertical margins adjoin in block
// flow, how they combine, and what keeps them apart.

fn block_margins(top: f32, bottom: f32) -> Sides<LengthPercentageAuto> {
    Sides {
        top: LengthPercentageAuto::Px(top),
        bottom: LengthPercentageAuto::Px(bottom),
        ..Sides::all(LengthPercentageAuto::Px(0.0))
    }
}

/// A block-level box with `style`.
fn flow_box(tree: &mut LayoutTree, dom: u32, style: ComputedStyle) -> taffy::NodeId {
    tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            ..style
        }),
        dom,
    )
}

/// A 10px high block with `top` and `bottom` margins.
fn spaced(tree: &mut LayoutTree, dom: u32, top: f32, bottom: f32) -> taffy::NodeId {
    flow_box(
        tree,
        dom,
        ComputedStyle {
            height: LengthPercentageAuto::Px(10.0),
            margin: block_margins(top, bottom),
            ..Default::default()
        },
    )
}

/// A 200px wide root holding `children`, laid out.
fn lay_out_root(tree: &mut LayoutTree, root: taffy::NodeId, children: &[taffy::NodeId]) {
    tree.set_children(root, children);
    tree.compute(200.0, 400.0);
}

fn new_root(tree: &mut LayoutTree) -> taffy::NodeId {
    flow_box(
        tree,
        0,
        ComputedStyle {
            width: LengthPercentageAuto::Px(200.0),
            ..Default::default()
        },
    )
}

#[test]
fn the_root_keeps_its_first_and_last_childs_margins_inside_it() {
    let mut tree = LayoutTree::new();
    let root = new_root(&mut tree);
    let body = spaced(&mut tree, 1, 8.0, 8.0);
    lay_out_root(&mut tree, root, &[body]);

    assert_eq!(tree.layout(root).y(), 0.0);
    assert_eq!(tree.layout(body).y(), 8.0, "the root's margins never collapse");
    assert_eq!(tree.layout(root).height(), 26.0);
}

/// `overflow: hidden` makes a box a formatting context root its children's
/// margins stay inside; `overflow: clip` does not (CSS Overflow 3 §3.1).
#[test]
fn a_hidden_overflow_box_holds_its_childs_margin_but_a_clipping_one_lets_it_through() {
    for (overflow, child_y, wrapper_y, wrapper_height) in
        [(Overflow::Hidden, 12.0, 0.0, 22.0), (Overflow::Clip, 0.0, 12.0, 10.0)]
    {
        let mut tree = LayoutTree::new();
        let root = new_root(&mut tree);
        let wrapper = flow_box(
            &mut tree,
            1,
            ComputedStyle {
                overflow_x: overflow,
                overflow_y: overflow,
                ..Default::default()
            },
        );
        let child = spaced(&mut tree, 2, 12.0, 0.0);
        tree.set_children(wrapper, &[child]);
        lay_out_root(&mut tree, root, &[wrapper]);

        assert_eq!(tree.layout(child).y(), child_y, "{overflow:?}");
        assert_eq!(tree.layout(wrapper).y(), wrapper_y, "{overflow:?}");
        assert_eq!(tree.layout(wrapper).height(), wrapper_height, "{overflow:?}");
    }
}

/// Adjoining margins collapse to the largest positive margin plus the most
/// negative one, through any empty block between them.
#[test]
fn adjoining_margins_add_the_largest_positive_to_the_most_negative() {
    for (first_bottom, gap, last_top, last_y) in [
        (20.0, None, -5.0, 25.0),
        (-5.0, None, -12.0, -2.0),
        (20.0, Some((30.0, -8.0)), -4.0, 32.0),
    ] {
        let mut tree = LayoutTree::new();
        let root = new_root(&mut tree);
        let first = spaced(&mut tree, 1, 0.0, first_bottom);
        let last = spaced(&mut tree, 3, last_top, 0.0);
        let children = match gap {
            Some((top, bottom)) => {
                let empty = flow_box(
                    &mut tree,
                    2,
                    ComputedStyle {
                        margin: block_margins(top, bottom),
                        ..Default::default()
                    },
                );
                vec![first, empty, last]
            }
            None => vec![first, last],
        };
        lay_out_root(&mut tree, root, &children);

        assert_eq!(tree.layout(last).y(), last_y, "{first_bottom} {gap:?} {last_top}");
    }
}

/// Siblings that are formatting context roots themselves still collapse
/// their own margins with each other.
#[test]
fn siblings_that_hold_their_own_childrens_margins_still_collapse_with_each_other() {
    let mut tree = LayoutTree::new();
    let root = new_root(&mut tree);
    let cards: Vec<_> = (1..=2)
        .map(|dom| {
            flow_box(
                &mut tree,
                dom,
                ComputedStyle {
                    height: LengthPercentageAuto::Px(10.0),
                    margin: block_margins(4.0, 4.0),
                    overflow_x: Overflow::Hidden,
                    overflow_y: Overflow::Hidden,
                    ..Default::default()
                },
            )
        })
        .collect();
    lay_out_root(&mut tree, root, &cards);

    assert_eq!(tree.layout(cards[0]).y(), 4.0);
    assert_eq!(tree.layout(cards[1]).y(), 18.0, "4px and 4px collapse to 4px");
}

/// Padding or a border between a parent's edge and its child's margin keeps
/// the margin inside the parent.
#[test]
fn padding_between_a_parent_and_its_child_keeps_the_childs_margin_inside() {
    let mut tree = LayoutTree::new();
    let root = new_root(&mut tree);
    let top = flow_box(
        &mut tree,
        1,
        ComputedStyle {
            padding: Sides {
                top: LengthPercentage::Px(1.0),
                ..Sides::all(LengthPercentage::Px(0.0))
            },
            ..Default::default()
        },
    );
    let top_child = spaced(&mut tree, 2, 10.0, 0.0);
    tree.set_children(top, &[top_child]);
    let bottom = flow_box(
        &mut tree,
        3,
        ComputedStyle {
            border_width: Sides {
                bottom: LengthPercentage::Px(1.0),
                ..Sides::all(LengthPercentage::Px(0.0))
            },
            border_style: Sides::all(acacia_ui_style::BorderStyle::Solid),
            ..Default::default()
        },
    );
    let bottom_child = spaced(&mut tree, 4, 0.0, 10.0);
    tree.set_children(bottom, &[bottom_child]);
    lay_out_root(&mut tree, root, &[top, bottom]);

    assert_eq!(tree.layout(top).y(), 0.0);
    assert_eq!(tree.layout(top_child).y(), 11.0);
    assert_eq!(tree.layout(bottom).y(), 21.0);
    assert_eq!(tree.layout(bottom).height(), 21.0, "10 + 10 + the 1px border");
}

/// A last child's bottom margin collapses with its parent's only while the
/// parent's height is `auto` and not raised by `min-height`.
#[test]
fn a_definite_or_minimum_height_keeps_the_last_childs_bottom_margin_inside() {
    for (height, min_height, next_y) in [
        (LengthPercentageAuto::Auto, LengthPercentageAuto::Auto, 25.0),
        (LengthPercentageAuto::Px(30.0), LengthPercentageAuto::Auto, 30.0),
        (LengthPercentageAuto::Auto, LengthPercentageAuto::Px(30.0), 30.0),
    ] {
        let mut tree = LayoutTree::new();
        let root = new_root(&mut tree);
        let parent = flow_box(
            &mut tree,
            1,
            ComputedStyle {
                height,
                min_height,
                ..Default::default()
            },
        );
        let child = spaced(&mut tree, 2, 0.0, 15.0);
        tree.set_children(parent, &[child]);
        let next = spaced(&mut tree, 3, 0.0, 0.0);
        lay_out_root(&mut tree, root, &[parent, next]);

        assert_eq!(tree.layout(next).y(), next_y, "{height:?} {min_height:?}");
    }
}

/// Clearance puts a cleared block's border edge below the float, whatever
/// its own top margin.
#[test]
fn clearance_puts_a_cleared_block_below_the_float() {
    use acacia_ui_style::{Clear, Float};

    let mut tree = LayoutTree::new();
    let root = new_root(&mut tree);
    let float = flow_box(
        &mut tree,
        1,
        ComputedStyle {
            float: Float::Left,
            width: LengthPercentageAuto::Px(50.0),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        },
    );
    let cleared = flow_box(
        &mut tree,
        2,
        ComputedStyle {
            clear: Clear::Left,
            height: LengthPercentageAuto::Px(10.0),
            margin: block_margins(10.0, 0.0),
            ..Default::default()
        },
    );
    lay_out_root(&mut tree, root, &[float, cleared]);

    assert_eq!(tree.layout(cleared).y(), 40.0);
}

/// Floats, inline blocks and absolutely positioned boxes establish a block
/// formatting context, so their first child's margin stays inside them.
#[test]
fn floats_inline_blocks_and_positioned_boxes_hold_their_childs_margin() {
    use acacia_ui_style::Float;

    let styles = [
        ComputedStyle {
            float: Float::Left,
            width: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        },
        ComputedStyle {
            display: Display::InlineBlock,
            width: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        },
        ComputedStyle {
            position: Position::Absolute,
            width: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        },
    ];
    for style in styles {
        let label = format!("{:?} {:?} {:?}", style.display, style.float, style.position);
        let mut tree = LayoutTree::new();
        let root = new_root(&mut tree);
        let container = tree.add_test_node(computed_to_taffy(&style), 1);
        let child = spaced(&mut tree, 2, 10.0, 0.0);
        tree.set_children(container, &[child]);
        lay_out_root(&mut tree, root, &[container]);

        assert_eq!(tree.layout(container).y(), 0.0, "{label}");
        assert_eq!(tree.layout(child).y(), 10.0, "{label}");
    }
}
