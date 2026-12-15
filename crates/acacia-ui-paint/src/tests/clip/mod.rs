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
        &ClipShape::Rect([100.0, 100.0, 200.0, 200.0]),
        "a node still states the shape it was given, not the intersection"
    );
    assert!(
        tree.is_rectangular(inner),
        "rectangles nest to a rectangle, so a scissor still cuts this exactly"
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

/// A shaped clip scissors to the box its shape fits inside and cuts the rest
/// per pixel: the scissor is only ever too generous, and the shape settles what
/// it was too generous about.
#[test]
fn a_shaped_clip_scissors_to_the_box_its_shape_fits_inside() {
    let mut tree = ClipTree::new();
    let ellipse = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [100.0, 100.0],
            radii: [50.0, 20.0],
        },
    );

    assert_eq!(tree.scissor(ellipse), Some([50, 80, 100, 40]));
    assert!(
        !tree.is_rectangular(ellipse),
        "a scissor cannot cut an ellipse, so the batch needs coverage as well"
    );
    assert!(tree.contains(ellipse, [100.0, 100.0]));
    assert!(tree.contains(ellipse, [150.0, 100.0]), "on the boundary");
    assert!(
        !tree.contains(ellipse, [50.0, 80.0]),
        "the corner of the scissor is outside the shape it bounds"
    );
    assert!(!tree.contains(ellipse, [151.0, 100.0]));
}

/// A circle is an ellipse whose radii agree, so it is the same node kind and
/// answers with the same rule rather than one of its own.
#[test]
fn a_circle_is_an_ellipse_that_agrees_with_itself() {
    let mut tree = ClipTree::new();
    let circle = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [50.0, 50.0],
            radii: [30.0, 30.0],
        },
    );
    assert!(tree.contains(circle, [50.0, 20.0]));
    assert!(tree.contains(circle, [71.0, 71.0]), "inside on the diagonal");
    assert!(
        !tree.contains(circle, [72.0, 72.0]),
        "past the radius on the diagonal, though still inside the scissor"
    );
}

/// A rounded rectangle cuts its corners and nothing else, so an edge stays
/// straight all the way to where its corner starts.
#[test]
fn a_rounded_rectangle_cuts_only_its_corners() {
    let mut tree = ClipTree::new();
    let rounded = tree.push_shape(
        ClipId::ROOT,
        ClipShape::rounded_rect([0.0, 0.0, 100.0, 100.0], [[20.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]]),
    );

    assert_eq!(tree.scissor(rounded), Some([0, 0, 100, 100]));
    assert!(!tree.is_rectangular(rounded));
    assert!(
        !tree.contains(rounded, [1.0, 1.0]),
        "the rounded corner cuts what the square one kept"
    );
    assert!(tree.contains(rounded, [0.0, 50.0]), "below the corner");
    assert!(tree.contains(rounded, [0.0, 100.0]), "the square corner");
    assert!(tree.contains(rounded, [20.0, 0.0]), "where the corner ends");
}

/// A rectangle written as a rounded one with nothing rounded is a rectangle, so
/// it keeps the scissor fast path however it was stated.
#[test]
fn rounding_nothing_leaves_a_plain_rectangle() {
    let rect = [0.0, 0.0, 10.0, 10.0];
    assert_eq!(ClipShape::rounded_rect(rect, [[0.0; 2]; 4]), ClipShape::Rect(rect));

    let mut tree = ClipTree::new();
    let clip = tree.push_shape(ClipId::ROOT, ClipShape::rounded_rect(rect, [[0.0; 2]; 4]));
    assert!(tree.is_rectangular(clip));
    assert_eq!(
        clip,
        tree.push_rect(ClipId::ROOT, rect),
        "and it is the same node the plain rectangle states"
    );
}

#[test]
fn corner_overlap_scales_both_axes_without_capping_individual_corners() {
    let shape = ClipShape::rounded_rect([0.0, 0.0, 100.0, 50.0], [[80.0, 10.0], [0.0; 2], [0.0; 2], [0.0; 2]]);
    assert!(!shape.contains([20.0, 1.0]));
    assert!(shape.contains([2.0, 9.0]));
    assert_eq!(
        super::constrain_corner_radii([[80.0, 20.0]; 4], 100.0, 50.0),
        [[50.0, 12.5]; 4]
    );
    assert_eq!(
        super::constrain_corner_radii([[f32::MAX; 2]; 4], 100.0, 50.0),
        [[25.0; 2]; 4]
    );
    let mask = super::UIClipMaskUniform::of(&shape, 0).unwrap();
    assert_eq!(mask.radii_x, [80.0, 0.0, 0.0, 0.0]);
    assert_eq!(mask.radii_y, [10.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        ClipShape::rounded_rect([0.0, 0.0, 100.0, 50.0], [[20.0, 0.0]; 4]),
        ClipShape::Rect([0.0, 0.0, 100.0, 50.0])
    );
}

/// The two fill rules part company on an outline that crosses itself, which is
/// the only place the choice is visible: the middle of a star belongs to the
/// nonzero rule and not to the even-odd one.
#[test]
fn a_polygons_fill_rule_decides_its_crossings() {
    let star = vec![
        [100.0, 200.0],
        [41.0, 19.0],
        [195.0, 131.0],
        [5.0, 131.0],
        [159.0, 19.0],
    ];
    let mut tree = ClipTree::new();
    let nonzero = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Polygon {
            points: star.clone(),
            even_odd: false,
        },
    );
    let even_odd = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Polygon {
            points: star,
            even_odd: true,
        },
    );

    assert_eq!(tree.scissor(nonzero), Some([5, 19, 190, 181]));
    assert!(tree.contains(nonzero, [100.0, 100.0]));
    assert!(!tree.contains(even_odd, [100.0, 100.0]));

    // Everywhere else the two agree: a point in an arm is inside either way,
    // and one outside the outline is outside either way.
    for clip in [nonzero, even_odd] {
        assert!(tree.contains(clip, [100.0, 180.0]));
        assert!(!tree.contains(clip, [100.0, 210.0]));
    }
}

/// A polygon drawn around the whole box keeps the edge a rectangle keeps, so
/// swapping one for the other never loses the last row of pixels.
#[test]
fn a_point_on_a_polygons_edge_is_inside() {
    let mut tree = ClipTree::new();
    let square = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Polygon {
            points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]],
            even_odd: false,
        },
    );
    assert!(tree.contains(square, [100.0, 100.0]));
    assert!(tree.contains(square, [100.0, 50.0]));
    assert!(tree.contains(square, [50.0, 0.0]));
    assert!(!tree.contains(square, [100.5, 50.0]));
}

/// A polygon of fewer than three points encloses nothing, so it cuts everything
/// away rather than being ignored.
#[test]
fn a_polygon_that_encloses_nothing_cuts_everything_away() {
    let mut tree = ClipTree::new();
    let line = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Polygon {
            points: vec![[0.0, 0.0], [10.0, 10.0]],
            even_odd: false,
        },
    );
    assert_eq!(tree.scissor(line), Some([0, 0, 0, 0]));
    assert!(!tree.contains(line, [5.0, 5.0]));
}

/// A shaped clip nests like any other: a point has to survive every shape in
/// the chain, not just the rectangle they bound.
#[test]
fn a_shape_nests_inside_whatever_already_cut_it() {
    let mut tree = ClipTree::new();
    let outer = tree.push_rect(ClipId::ROOT, [0.0, 0.0, 100.0, 100.0]);
    let circle = tree.push_shape(
        outer,
        ClipShape::Ellipse {
            center: [100.0, 100.0],
            radii: [60.0, 60.0],
        },
    );

    assert_eq!(
        tree.scissor(circle),
        Some([40, 40, 60, 60]),
        "the scissor is where the rectangle and the circle's box overlap"
    );
    assert!(!tree.is_rectangular(circle));
    assert!(tree.contains(circle, [60.0, 60.0]));
    assert!(
        !tree.contains(circle, [45.0, 45.0]),
        "inside the scissor, outside the circle"
    );
    assert!(
        !tree.contains(circle, [110.0, 100.0]),
        "inside the circle, outside the rectangle above it"
    );
}

#[test]
fn isolated_content_keeps_only_clips_inside_its_boundary() {
    let mut tree = ClipTree::new();
    let boundary = tree.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [20.0; 2],
            radii: [5.0; 2],
        },
    );
    let inner = tree.push_shape(
        boundary,
        ClipShape::RoundedRect {
            rect: [-8.0, -4.0, 50.0, 40.0],
            radii: [[3.0; 2]; 4],
        },
    );
    assert_eq!(tree.rect_since(inner, boundary), Some([-8.0, -4.0, 50.0, 40.0]));
    assert_eq!(tree.stencil_chain_since(inner, boundary).len(), 1);
    assert_eq!(tree.stencil_chain(inner).len(), 2);
    assert_eq!(tree.rect_since(boundary, boundary), None);
    assert!(tree.stencil_chain_since(boundary, boundary).is_empty());
}

#[test]
fn transformed_clips_preserve_curves_under_rotation_and_collapse_back_to_scissors() {
    let rect = [0.0, 0.0, 40.0, 20.0];
    let rounded = ClipShape::rounded_rect(rect, [[8.0; 2]; 4]);

    let translation = glam::Mat4::from_translation(glam::vec3(10.0, 5.0, 0.0)).to_cols_array();
    let translated = rounded.clone().transformed(translation);
    assert!(!translated.is_rectangular());
    assert!(matches!(
        translated,
        ClipShape::RoundedRect {
            rect: [10.0, 5.0, 40.0, 20.0],
            ..
        }
    ));

    let rot45 = glam::Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4).to_cols_array();
    let rotated = ClipShape::Rect([-10.0, -10.0, 20.0, 20.0]).transformed(rot45);
    assert!(matches!(rotated, ClipShape::Transformed { .. }));
    assert!(!rotated.is_rectangular());
    assert!(super::is_maskable(&rotated));
    assert!(rotated.contains([0.0, 0.0]));
    assert!(rotated.contains([13.5, 0.0]));
    assert!(!rotated.contains([9.0, 9.0]));

    let mask = super::UIClipMaskUniform::of(&rotated, 0).expect("rotated rect needs stencil mask");
    assert_eq!(mask.params[0], 0);
    assert_eq!(mask.shape_rect, [-10.0, -10.0, 20.0, 20.0]);
    assert!(mask.rect[2] > 28.0 && mask.rect[3] > 28.0);

    let unrot = glam::Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_4).to_cols_array();
    let restored = rotated.transformed(unrot);
    assert!(restored.contains([0.0, 0.0]));
    assert!(restored.contains([-9.9, -9.9]));
    assert!(!restored.contains([10.5, 0.0]));
}
