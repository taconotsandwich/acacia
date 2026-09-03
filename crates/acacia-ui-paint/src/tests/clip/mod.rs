use super::*;

/// The root is the clip nothing is under: it cuts nothing away, so it names no
/// scissor and lets every point through.
#[test]
fn the_root_cuts_nothing() {
    let tree = ClipTree::new();
    assert_eq!(tree.rect(ClipId::ROOT), None);
    assert_eq!(tree.scissor(ClipId::ROOT), None);
    assert!(tree.contains(ClipId::ROOT, [-1000.0, 1000.0]));
    assert!(tree.is_empty(), "a fresh tree holds nothing but its root");
}

/// Nesting is intersection, and the tree does it once so a batch under a nested
/// clip reads a single rectangle rather than walking its ancestors.
#[test]
fn a_nested_clip_is_the_intersection_of_its_chain() {
    let mut tree = ClipTree::new();
    let outer = tree.push_rect(ClipId::ROOT, [0.0, 0.0, 200.0, 200.0]);
    let inner = tree.push_rect(outer, [100.0, 100.0, 200.0, 200.0]);

    assert_eq!(tree.rect(outer), Some([0.0, 0.0, 200.0, 200.0]));
    assert_eq!(tree.scissor(inner), Some([100, 100, 100, 100]));
    assert_eq!(
        tree.shape(inner),
        ClipShape::Rect([100.0, 100.0, 200.0, 200.0]),
        "a node still states the shape it was given, not the intersection"
    );
    assert_eq!(tree.parent(inner), outer);
}

/// Clips that miss each other let nothing through, which is not the same as
/// letting everything through: the scissor is empty and no point survives.
#[test]
fn clips_that_miss_each_other_pass_nothing() {
    let mut tree = ClipTree::new();
    let left = tree.push_rect(ClipId::ROOT, [0.0, 0.0, 50.0, 50.0]);
    let right = tree.push_rect(left, [100.0, 100.0, 50.0, 50.0]);

    assert_eq!(tree.scissor(right), Some([0, 0, 0, 0]));
    assert!(!tree.contains(right, [25.0, 25.0]));
    assert!(!tree.contains(right, [0.0, 0.0]));

    // Clips that only touch along an edge enclose no area, so they pass
    // nothing either.
    let touching = tree.push_rect(left, [50.0, 0.0, 50.0, 50.0]);
    assert_eq!(tree.scissor(touching), Some([0, 0, 0, 0]));
}

/// A box collapsed to nothing along one axis encloses no area, so it shows
/// nothing rather than everything.
#[test]
fn a_rectangle_with_no_area_cuts_everything_away() {
    let mut tree = ClipTree::new();
    let collapsed = tree.push_rect(ClipId::ROOT, [10.0, 10.0, 0.0, 20.0]);
    assert_eq!(tree.scissor(collapsed), Some([0, 0, 0, 0]));
    assert!(!tree.contains(collapsed, [10.0, 20.0]));
}

/// The same shape under the same parent is the same clip, so a subtree whose
/// children all clip identically is one node however many batches point at it.
#[test]
fn the_same_clip_under_the_same_parent_is_one_node() {
    let mut tree = ClipTree::new();
    let first = tree.push_rect(ClipId::ROOT, [0.0, 0.0, 10.0, 10.0]);
    let again = tree.push_rect(ClipId::ROOT, [0.0, 0.0, 10.0, 10.0]);
    assert_eq!(first, again);
    assert_eq!(tree.len(), 2, "the root and the one clip");

    // The same rectangle under a different parent is a different clip, because
    // what it lets through is different.
    let nested = tree.push_rect(first, [0.0, 0.0, 10.0, 10.0]);
    assert_ne!(nested, first);
    assert_eq!(tree.len(), 3);
}

/// A point on a clip's own edge is inside it: the pointer reaches the last row
/// of pixels the scissor keeps.
#[test]
fn a_point_on_the_edge_is_inside() {
    let mut tree = ClipTree::new();
    let clip = tree.push_rect(ClipId::ROOT, [10.0, 10.0, 40.0, 20.0]);
    assert!(tree.contains(clip, [10.0, 10.0]));
    assert!(tree.contains(clip, [50.0, 30.0]));
    assert!(!tree.contains(clip, [50.1, 30.0]));
    assert!(!tree.contains(clip, [10.0, 9.9]));
}

/// A scissor is unsigned, so a clip reaching off the top-left of the canvas is
/// clamped where the scissor is read rather than where the clip is stated: what
/// the tree says a box clips to does not change with where the box sits.
#[test]
fn a_scissor_never_starts_before_the_target() {
    let mut tree = ClipTree::new();
    let clip = tree.push_rect(ClipId::ROOT, [-20.0, -30.0, 100.0, 100.0]);
    assert_eq!(tree.rect(clip), Some([-20.0, -30.0, 100.0, 100.0]));
    assert_eq!(tree.scissor(clip), Some([0, 0, 100, 100]));
}

#[test]
fn clearing_leaves_the_root() {
    let mut tree = ClipTree::new();
    tree.push_rect(ClipId::ROOT, [0.0, 0.0, 10.0, 10.0]);
    tree.clear();
    assert!(tree.is_empty());
    assert_eq!(tree.scissor(ClipId::ROOT), None);
}
