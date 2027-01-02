use super::*;
use crate::{LayoutTree, computed_to_taffy};
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_style::{ComputedStyle, Display, FlexDirection, LengthPercentageAuto};

fn ent(index: u32) -> Entity {
    Entity::new(index, 1)
}

fn flex_row() -> ComputedStyle {
    ComputedStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        width: LengthPercentageAuto::Px(300.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    }
}

fn item(order: i32) -> ComputedStyle {
    ComputedStyle {
        display: Display::Block,
        order,
        width: LengthPercentageAuto::Px(100.0),
        height: LengthPercentageAuto::Px(100.0),
        ..Default::default()
    }
}

#[test]
fn children_are_traversed_by_order_then_source_position() {
    let orders = [(ent(1), 2i32), (ent(2), -1), (ent(3), 2), (ent(4), 0)];
    let children: Vec<Entity> = orders.iter().map(|(node, _)| *node).collect();
    let mut visual = VisualOrder::default();

    assert!(visual.record(ent(0), &flex_row(), &children, |child| {
        orders[(child.index() - 1) as usize].1
    }));

    assert_eq!(
        visual.children(ent(0), &children),
        &[ent(2), ent(4), ent(1), ent(3)],
        "items sort by order, and items sharing one keep their source positions"
    );
}

#[test]
fn a_source_ordered_container_records_nothing() {
    let children = [ent(1), ent(2), ent(3)];
    let mut visual = VisualOrder::default();

    assert!(!visual.record(ent(0), &flex_row(), &children, |_| 0));
    assert!(visual.is_empty());
    assert_eq!(
        visual.children(ent(0), &children),
        &children,
        "a container with nothing to reorder walks the document's own children"
    );
}

#[test]
fn a_block_container_leaves_its_children_in_source_order() {
    let children = [ent(1), ent(2)];
    let block = ComputedStyle {
        display: Display::Block,
        ..Default::default()
    };
    let mut visual = VisualOrder::default();

    assert!(!visual.record(ent(0), &block, &children, |child| if child == ent(1) { 5 } else { 0 }));
    assert_eq!(
        visual.children(ent(0), &children),
        &children,
        "`order` applies to flex and grid items only"
    );
}

#[test]
fn a_recorded_traversal_reports_only_real_changes() {
    let children = [ent(1), ent(2)];
    let mut visual = VisualOrder::default();

    assert!(visual.record(ent(0), &flex_row(), &children, |child| -(child.index() as i32)));
    assert!(
        !visual.record(ent(0), &flex_row(), &children, |child| -(child.index() as i32)),
        "an unchanged traversal is not a change"
    );
    assert!(
        visual.record(ent(0), &flex_row(), &children, |_| 0),
        "returning to source order is a change"
    );
    assert!(visual.is_empty());
}

#[test]
fn taffy_lays_flex_items_out_in_the_recorded_order() {
    let mut tree = LayoutTree::new();
    let container = tree.add_node(computed_to_taffy(&flex_row()), ent(0));
    let first = tree.add_node(computed_to_taffy(&item(2)), ent(1));
    let second = tree.add_node(computed_to_taffy(&item(1)), ent(2));
    let third = tree.add_node(computed_to_taffy(&item(0)), ent(3));
    tree.set_root(container);
    tree.add_child(container, first);
    tree.add_child(container, second);
    tree.add_child(container, third);

    let children = [ent(1), ent(2), ent(3)];
    let taffy = [first, second, third];
    let mut visual = VisualOrder::default();
    let orders = [2i32, 1, 0];
    assert!(visual.record(ent(0), &flex_row(), &children, |child| {
        orders[(child.index() - 1) as usize]
    }));
    let ordered: Vec<taffy::NodeId> = visual
        .children(ent(0), &children)
        .iter()
        .map(|child| taffy[(child.index() - 1) as usize])
        .collect();
    tree.set_children(container, &ordered);
    tree.compute(300.0, 100.0);

    assert_eq!(tree.layout(third).x(), 0.0, "order 0 is laid out first");
    assert_eq!(tree.layout(second).x(), 100.0);
    assert_eq!(tree.layout(first).x(), 200.0, "order 2 is laid out last");
}

#[test]
fn inline_flex_and_inline_grid_order_their_children() {
    let children = [ent(1), ent(2), ent(3)];
    for display in [Display::InlineFlex, Display::InlineGrid] {
        let style = ComputedStyle {
            display,
            ..Default::default()
        };
        assert!(orders_children(&style), "{display:?} orders its children");
        let mut visual = VisualOrder::default();
        assert!(visual.record(ent(0), &style, &children, |child| -(child.index() as i32)));
        assert_eq!(visual.children(ent(0), &children), &[ent(3), ent(2), ent(1)]);
    }
}
