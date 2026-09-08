// A layer is a batch range plus the surface it resolves into. These pin the
// tree half of that: what a layer holds, how large a surface it needs, and
// where that surface goes back. The plan half -- which layers get one, and out
// of which slots -- is pinned next to the planner.

use super::*;

/// Every walk over the tree counts on a layer's id sitting above its parent's,
/// because that is what makes counting down an order in which a child is
/// always reached before whatever composites it.
#[test]
fn a_layer_is_numbered_above_the_one_that_composites_it() {
    let mut tree = UiLayerTree::new();
    let outer = tree.open(UiLayerId::ROOT, 0, 0.0);
    let inner = tree.open(outer, 1, 0.0);
    let sibling = tree.open(UiLayerId::ROOT, 4, 0.0);

    assert!(outer < inner, "a child is numbered after its parent");
    assert_eq!(tree.parent(inner), Some(outer));
    assert_eq!(tree.parent(outer), Some(UiLayerId::ROOT));
    assert_eq!(tree.parent(UiLayerId::ROOT), None, "the root has no parent");
    assert_eq!(tree.depth(inner), 2);
    assert_eq!(tree.depth(UiLayerId::ROOT), 0);

    assert_eq!(
        tree.resolve_order().collect::<Vec<_>>(),
        vec![sibling, inner, outer],
        "every layer is resolved before the one that composites it, and the \
         root -- which has no surface -- is not resolved at all"
    );
    assert_eq!(
        tree.children(UiLayerId::ROOT).collect::<Vec<_>>(),
        vec![outer, sibling]
    );
}

#[test]
fn a_frame_that_isolated_nothing_holds_the_root_alone() {
    let mut tree = UiLayerTree::new();
    assert!(tree.is_empty());
    assert_eq!(tree.len(), 1);

    tree.open(UiLayerId::ROOT, 0, 0.0);
    assert!(!tree.is_empty());

    tree.clear();
    assert!(tree.is_empty(), "a frame starts from the root again");
    assert_eq!(tree.len(), 1);
}

/// A layer's surface has to cover what its whole subtree drew, so the walk
/// grows it with every box, and the union of them is the extent.
#[test]
fn bounds_hold_every_box_the_subtree_drew() {
    let mut tree = UiLayerTree::new();
    let layer = tree.open(UiLayerId::ROOT, 0, 0.0);

    assert_eq!(
        tree.content(layer),
        None,
        "a layer that has drawn nothing has no extent to resolve into"
    );
    assert_eq!(tree.bounds(layer), None);
    assert_eq!(tree.surface_size(layer), None);

    tree.grow(layer, [10.0, 20.0, 30.0, 40.0]);
    assert_eq!(tree.content(layer), Some([10.0, 20.0, 30.0, 40.0]));

    tree.grow(layer, [0.0, 50.0, 20.0, 20.0]);
    assert_eq!(
        tree.content(layer),
        Some([0.0, 20.0, 40.0, 50.0]),
        "the second box reaches left of the first and below it"
    );
}

/// An effect says how far outside the subtree it reads, and the surface is
/// sized from that. Nothing about an effect sizes a surface itself.
#[test]
fn a_surface_covers_what_the_effect_composing_it_reaches_for() {
    let mut tree = UiLayerTree::new();
    let plain = tree.open(UiLayerId::ROOT, 0, 0.0);
    let blurred = tree.open(UiLayerId::ROOT, 0, 4.5);
    tree.grow(plain, [10.0, 10.0, 30.0, 20.0]);
    tree.grow(blurred, [10.0, 10.0, 30.0, 20.0]);

    assert_eq!(tree.reach(blurred), 4.5);
    assert_eq!(tree.bounds(plain), Some([10.0, 10.0, 30.0, 20.0]));
    assert_eq!(tree.bounds(blurred), Some([5.5, 5.5, 39.0, 29.0]));
    assert_eq!(
        tree.surface_size(blurred),
        Some((39, 29)),
        "bounds are rounded out, because a surface half a pixel short cuts \
         what the layer drew"
    );
}

/// A child's span is where its batches were emitted, so compositing it there
/// puts the subtree back in the order it was painted rather than on top of
/// everything.
#[test]
fn a_canvas_composites_a_layer_where_its_batches_sat() {
    let mut tree = UiLayerTree::new();
    let layer = tree.open(UiLayerId::ROOT, 2, 0.0);
    tree.close(layer, 5);

    assert_eq!(tree.batches(layer), 2..5);
    assert_eq!(
        tree.canvas_steps(0..7),
        vec![
            UiLayerStep::Batches(0..2),
            UiLayerStep::Composite(layer),
            UiLayerStep::Batches(5..7),
        ]
    );
    assert_eq!(
        tree.canvas_steps(7..9),
        vec![UiLayerStep::Batches(7..9)],
        "another canvas draws its own batches and composites nothing of this one"
    );
    assert_eq!(
        tree.steps(UiLayerId::ROOT),
        Vec::new(),
        "the root holds no span of its own -- a canvas names what it draws"
    );
}

#[test]
fn a_nested_layer_splits_the_batches_of_the_one_that_composites_it() {
    let mut tree = UiLayerTree::new();
    let outer = tree.open(UiLayerId::ROOT, 1, 0.0);
    let inner = tree.open(outer, 3, 0.0);
    tree.close(inner, 5);
    tree.close(outer, 8);

    assert_eq!(
        tree.steps(outer),
        vec![
            UiLayerStep::Batches(1..3),
            UiLayerStep::Composite(inner),
            UiLayerStep::Batches(5..8),
        ]
    );
    assert_eq!(
        tree.canvas_steps(0..9),
        vec![
            UiLayerStep::Batches(0..1),
            UiLayerStep::Composite(outer),
            UiLayerStep::Batches(8..9),
        ],
        "the canvas composites the outer layer whole; what is nested inside it \
         is the outer layer's business"
    );
}

#[test]
fn a_layer_that_drew_no_batches_is_composited_by_nobody() {
    let mut tree = UiLayerTree::new();
    let empty = tree.open(UiLayerId::ROOT, 3, 0.0);
    tree.close(empty, 3);

    assert_eq!(tree.batches(empty), 3..3);
    assert_eq!(
        tree.canvas_steps(0..6),
        vec![UiLayerStep::Batches(0..6)],
        "an empty span would otherwise split the canvas's own batches in two \
         around nothing"
    );
}

/// A layer is isolated because something is applied to the subtree as a whole,
/// and that something is the layer's own property rather than anything the
/// batches inside it carry.
#[test]
fn a_layer_says_what_composites_it() {
    let mut tree = UiLayerTree::new();
    let masked = tree.open(UiLayerId::ROOT, 0, 0.0);
    let effect = UiLayerEffect::Mask {
        source: crate::instance::UiImageSource::Asset("cutout".to_string()),
        mode: UiMaskMode::Luminance,
    };
    tree.set_effect(masked, effect.clone());

    assert_eq!(tree.effect(masked), &effect);
    assert_eq!(tree.effect(UiLayerId::ROOT), &UiLayerEffect::None);
}

/// Nothing composites the root, and a layer opened for a reason that needs no
/// compositing pass of its own carries no effect. Both are skipped, so
/// everything that walks the effects walks only the layers that have one.
#[test]
fn only_the_layers_something_composites_are_listed() {
    let mut tree = UiLayerTree::new();
    let plain = tree.open(UiLayerId::ROOT, 0, 0.0);
    let masked = tree.open(UiLayerId::ROOT, 2, 0.0);
    tree.set_effect(
        masked,
        UiLayerEffect::Mask {
            source: crate::instance::UiImageSource::Asset("cutout".to_string()),
            mode: UiMaskMode::Alpha,
        },
    );

    let listed: Vec<UiLayerId> = tree.effects().map(|(layer, _)| layer).collect();
    assert_eq!(listed, vec![masked]);
    assert_eq!(tree.effect(plain), &UiLayerEffect::None);
}

/// A mask names its image the way every other image is named, so whatever
/// resolves images for the frame needs to know nothing about masking to
/// resolve one.
#[test]
fn a_masks_image_is_named_the_way_every_image_is() {
    let effect = UiLayerEffect::Mask {
        source: crate::instance::UiImageSource::Asset("cutout".to_string()),
        mode: UiMaskMode::Alpha,
    };
    assert_eq!(
        effect.image_source().and_then(|s| s.asset_key()),
        Some("cutout")
    );
    assert_eq!(UiLayerEffect::None.image_source(), None);
}

/// A filter carries the operations, in order, and samples no image: what it
/// reads is the layer's own surface, which the tree already names.
#[test]
fn a_filter_carries_its_operations_and_asks_for_no_image() {
    let mut tree = UiLayerTree::new();
    let filtered = tree.open(UiLayerId::ROOT, 0, 12.0);
    let ops = vec![UiFilterOp::Blur(4.0), UiFilterOp::Saturate(1.5)];
    tree.set_effect(filtered, UiLayerEffect::Filter(ops.clone()));

    assert_eq!(tree.effect(filtered).filter_ops(), ops);
    assert_eq!(
        tree.effect(filtered).image_source(),
        None,
        "nothing has to be resolved for a frame on a filter's behalf"
    );
    assert_eq!(
        tree.reach(filtered),
        12.0,
        "how far a blur reads is settled before the layer is opened"
    );
}

/// A layer composites its bounds into its parent, not the boxes underneath it.
/// A blur inside another effect is the case that needs it: sizing the outer
/// surface from the boxes alone would cut the halo the inner one spread.
#[test]
fn a_closed_layer_hands_its_parent_what_it_spread() {
    let mut tree = UiLayerTree::new();
    let outer = tree.open(UiLayerId::ROOT, 0, 0.0);
    let inner = tree.open(outer, 0, 12.0);
    tree.grow(inner, [40.0, 20.0, 100.0, 60.0]);
    tree.close(inner, 2);
    tree.close(outer, 2);

    assert_eq!(tree.bounds(inner), Some([28.0, 8.0, 124.0, 84.0]));
    assert_eq!(
        tree.content(outer),
        Some([28.0, 8.0, 124.0, 84.0]),
        "the parent holds what the child composited, halo and all"
    );
}

/// A mask is not a filter and a filter is not a mask, so each reads only what
/// it carries and the pass that runs one never has to guess at the other.
#[test]
fn an_effect_answers_only_for_what_it_is() {
    let mask = UiLayerEffect::Mask {
        source: crate::instance::UiImageSource::Asset("cutout".to_string()),
        mode: UiMaskMode::Alpha,
    };
    assert_eq!(mask.filter_ops(), []);
    assert_eq!(UiLayerEffect::None.filter_ops(), []);

    let filter = UiLayerEffect::Filter(vec![UiFilterOp::Grayscale(1.0)]);
    assert_eq!(filter.image_source(), None);
    assert_ne!(filter, mask);
}

#[test]
fn a_surface_is_allocated_in_whole_blocks() {
    assert_eq!(padded_surface_size(1, 1), (64, 64));
    assert_eq!(padded_surface_size(64, 64), (64, 64));
    assert_eq!(padded_surface_size(65, 200), (128, 256));
    assert_eq!(
        padded_surface_size(0, 0),
        (64, 64),
        "a layer with no extent still asks for something a texture can be"
    );
}
