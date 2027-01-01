/// A 400 by 300 root, a positioned 200 by 200 box in it and an absolute 24 by
/// 16 box in that one, 10 from its left and 5 from its top.
fn hung_tree() -> (LayoutTree, [taffy::NodeId; 3]) {
    let mut tree = LayoutTree::new();
    let block = |width: f32, height: f32, position: Position| ComputedStyle {
        display: Display::Block,
        position,
        width: LengthPercentageAuto::Px(width),
        height: LengthPercentageAuto::Px(height),
        ..Default::default()
    };
    let root = tree.add_test_node(computed_to_taffy(&block(400.0, 300.0, Position::Static)), 0);
    let outer = tree.add_test_node(computed_to_taffy(&block(200.0, 200.0, Position::Relative)), 1);
    let mut hung = block(24.0, 16.0, Position::Absolute);
    hung.inset.left = LengthPercentageAuto::Px(10.0);
    hung.inset.top = LengthPercentageAuto::Px(5.0);
    let hung = tree.add_test_node(computed_to_taffy(&hung), 2);
    tree.add_child(root, outer);
    tree.add_child(outer, hung);
    tree.compute(400.0, 300.0);
    (tree, [root, outer, hung])
}

fn box_of(tree: &LayoutTree, node: taffy::NodeId) -> [f32; 4] {
    let rect = tree.layout(node);
    [rect.x(), rect.y(), rect.width(), rect.height()]
}

#[test]
fn a_box_the_root_reaches_no_more_gives_up_its_box_and_what_it_hung_from() {
    let (mut tree, [root, outer, hung]) = hung_tree();
    assert_eq!(box_of(&tree, outer), [0.0, 0.0, 200.0, 200.0]);
    assert_eq!(box_of(&tree, hung), [10.0, 5.0, 24.0, 16.0]);
    assert_eq!(tree.containing_block(hung), Some(outer));
    assert_eq!(tree.containing_block(outer), None);
    let sizes = [outer, hung].map(|node| tree.node_data(node).size_revision);
    tree.take_layout_changes();

    tree.remove_child(root, outer);
    tree.compute(400.0, 300.0);

    assert_eq!(box_of(&tree, outer), [0.0; 4]);
    assert_eq!(box_of(&tree, hung), [0.0; 4]);
    assert_eq!(tree.containing_block(hung), None);
    assert_eq!(
        [outer, hung].map(|node| tree.node_data(node).size_revision),
        sizes.map(|revision| revision + 1)
    );
    let changes = tree.take_layout_changes();
    assert!(changes.contains(&outer) && changes.contains(&hung) && !changes.contains(&root));

    tree.compute(400.0, 300.0);
    assert!(tree.take_layout_changes().is_empty(), "a box given up is given up once");

    tree.add_child(root, outer);
    tree.compute(400.0, 300.0);
    assert_eq!(box_of(&tree, hung), [10.0, 5.0, 24.0, 16.0]);
    assert_eq!(tree.containing_block(hung), Some(outer));
}

#[test]
fn a_node_added_again_under_its_key_starts_without_a_box() {
    let (mut tree, [root, outer, hung]) = hung_tree();
    tree.take_layout_changes();

    tree.remove_node(hung);
    assert_eq!(tree.containing_block(hung), None, "a key without a node hangs from none");
    let again = tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(30.0),
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        }),
        2,
    );
    assert_eq!(again, hung);
    assert_eq!(box_of(&tree, again), [0.0; 4]);
    assert_eq!(tree.containing_block(again), None);

    tree.compute(400.0, 300.0);
    assert_eq!(box_of(&tree, again), [0.0; 4]);
    assert!(
        tree.take_layout_changes().is_empty(),
        "the node the key had is gone, and the new one was not reached"
    );

    tree.add_child(outer, again);
    tree.compute(400.0, 300.0);
    assert_eq!(box_of(&tree, again), [0.0, 0.0, 30.0, 20.0]);
    assert_eq!(tree.containing_block(again), None, "it is in flow now");
    let changes = tree.take_layout_changes();
    assert!(changes.contains(&again) && !changes.contains(&root));
}

#[test]
fn a_box_hangs_from_none_once_its_containing_block_is_removed_or_it_is_in_flow() {
    let (mut tree, [_, outer, hung]) = hung_tree();
    tree.set_style(
        hung,
        computed_to_taffy(&ComputedStyle {
            display: Display::Block,
            width: LengthPercentageAuto::Px(24.0),
            height: LengthPercentageAuto::Px(16.0),
            ..Default::default()
        }),
    );
    tree.compute(400.0, 300.0);
    assert_eq!(tree.containing_block(hung), None);
    assert_eq!(box_of(&tree, hung), [0.0, 0.0, 24.0, 16.0]);

    let (mut tree, [_, outer_again, hung]) = hung_tree();
    assert_eq!(outer, outer_again);
    tree.remove_node(outer);
    assert_eq!(tree.containing_block(hung), None);
    assert_eq!(tree.containing_block(outer), None);
    assert_eq!(tree.hoisted_children(hung), &[] as &[taffy::NodeId]);
    assert_eq!(box_of(&tree, hung), [10.0, 5.0, 24.0, 16.0], "until the next layout");

    tree.compute(400.0, 300.0);
    assert_eq!(box_of(&tree, hung), [0.0; 4]);
}
