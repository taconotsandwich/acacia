use super::*;

#[test]
fn minimap_fit_region_unions_content_and_viewport() {
    // Content sits up-left of a viewport down-right of it; the framed region
    // is the tight union of both, so the whole graph and where you're looking
    // both stay on the map.
    let content = rect(-100.0, -50.0, 200.0, 100.0);
    let viewport = rect(0.0, 0.0, 400.0, 300.0);
    // Union spans x [-100, 400] (width 500) and y [-50, 300] (height 350).
    assert_eq!(minimap_fit_region(content, viewport), rect(-100.0, -50.0, 500.0, 350.0));
    assert_eq!(
        minimap_fit_region(rect(10.0, 0.0, 200.0, 100.0), rect(0.0, 0.0, 50.0, 50.0)),
        rect(0.0, 0.0, 210.0, 100.0)
    );
}

#[test]
fn minimap_fit_region_ignores_empty_content_sentinel() {
    // The empty-graph sentinel (zero-size content) drops out entirely: the
    // map frames the viewport rect alone.
    let viewport = rect(10.0, 20.0, 300.0, 200.0);
    assert_eq!(minimap_fit_region(rect(0.0, 0.0, 0.0, 0.0), viewport), viewport);
}

#[test]
fn minimap_transform_fits_uniformly_and_preserves_aspect() {
    // A 400x100 region in a 160x108 box is width-bound: scale = 160/400 =
    // 0.4 on BOTH axes (aspect preserved), and the 40px-tall projection is
    // centered vertically -> offset y = (108 - 40) / 2 = 34.
    let t = minimap_transform(rect(0.0, 0.0, 400.0, 100.0), [160.0, 108.0]);
    assert!((t.scale - 0.4).abs() < 1e-6);
    assert!((t.offset[0] - 0.0).abs() < 1e-6);
    assert!((t.offset[1] - 34.0).abs() < 1e-6);
}

#[test]
fn minimap_transform_maps_region_corners_into_the_box() {
    // With the fit above, the region's far corner projects to its scaled
    // extent inside the centered box: x hits the full 160 width, y lands at
    // the centered bottom of the 40px projection.
    let region = rect(0.0, 0.0, 400.0, 100.0);
    let t = minimap_transform(region, [160.0, 108.0]);
    let map = |p: [f32; 2]| {
        [
            t.offset[0] + (p[0] - region.x()) * t.scale,
            t.offset[1] + (p[1] - region.y()) * t.scale,
        ]
    };
    let top_left = map([region.x(), region.y()]);
    assert!((top_left[0] - 0.0).abs() < 1e-6);
    assert!((top_left[1] - 34.0).abs() < 1e-6);
    let bottom_right = map([region.x() + region.width(), region.y() + region.height()]);
    assert!((bottom_right[0] - 160.0).abs() < 1e-6);
    assert!((bottom_right[1] - 74.0).abs() < 1e-6);
}

#[test]
fn minimap_transform_degenerate_region_has_zero_scale() {
    // A zero-area region cannot be fitted; scale collapses to zero rather
    // than dividing by zero, and the whole box is "offset" (nothing drawn).
    let t = minimap_transform(rect(5.0, 5.0, 0.0, 0.0), [160.0, 108.0]);
    assert_eq!(t.scale, 0.0);
    assert!((t.offset[0] - 80.0).abs() < 1e-6);
    assert!((t.offset[1] - 54.0).abs() < 1e-6);
}

#[test]
fn graph_drag_snap_rounds_to_grid_without_alignment() {
    // A lone element with nothing to align against rounds both axes to the
    // 8px grid: 11 -> 8 (1.375 rounds to 1) and 5 -> 8 (0.625 rounds to 1).
    let dragged = GraphElementId::Node(rich_graph().nodes[0].id);
    let mut rects = BTreeMap::new();
    rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));

    let snap = graph_drag_snap(&rects, dragged, [11.0, 5.0], 8.0, 6.0);
    assert_eq!(snap.position, [8.0, 8.0]);
    assert!(snap.guides.is_empty());
}

#[test]
fn graph_drag_snap_alignment_beats_grid_on_x() {
    let graph = rich_graph();
    let dragged = GraphElementId::Node(graph.nodes[0].id);
    let other = GraphElementId::Group(graph.groups[0].id);
    let mut rects = BTreeMap::new();
    rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
    // Other's left edge sits 5px right of the dragged left at the desired x
    // (300, itself an exact grid multiple), so grid alone would keep 300 --
    // alignment must override to 305 and emit a single vertical guide.
    rects.insert(other, rect(305.0, 600.0, 100.0, 40.0));

    let snap = graph_drag_snap(&rects, dragged, [300.0, 5.0], 8.0, 6.0);
    assert_eq!(snap.position[0], 305.0);
    assert_eq!(snap.position[1], 8.0); // y has no match -> grid: 5 -> 8.
    assert_eq!(snap.guides.len(), 1);
    assert_eq!(snap.guides[0].orientation, "vertical");
    assert_eq!(snap.guides[0].position, 305.0);
}

#[test]
fn graph_drag_snap_axes_resolve_independently() {
    let graph = rich_graph();
    let dragged = GraphElementId::Node(graph.nodes[0].id);
    let x_match = GraphElementId::Group(graph.groups[0].id);
    let y_match = GraphElementId::Note(graph.notes[0].id);
    let mut rects = BTreeMap::new();
    rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
    // One element aligns only in x (left edge 305 near desired left 300), a
    // different one aligns only in y (top 62 near desired top 60). Each axis
    // snaps to its own match: x -> 305 (grid would be 304), y -> 62 (grid 64).
    rects.insert(x_match, rect(305.0, 900.0, 60.0, 60.0));
    rects.insert(y_match, rect(-900.0, 62.0, 40.0, 40.0));

    let snap = graph_drag_snap(&rects, dragged, [300.0, 60.0], 8.0, 6.0);
    assert_eq!(snap.position, [305.0, 62.0]);
    assert_eq!(snap.guides.len(), 2);
    assert!(snap.guides.iter().any(|g| g.orientation == "vertical"));
    assert!(snap.guides.iter().any(|g| g.orientation == "horizontal"));
}

#[test]
fn graph_drag_snap_guide_span_covers_both_rects() {
    let graph = rich_graph();
    let dragged = GraphElementId::Node(graph.nodes[0].id);
    let other = GraphElementId::Group(graph.groups[0].id);
    let mut rects = BTreeMap::new();
    rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
    // Left edges align (2px apart) but the other rect sits far below in y, so
    // the vertical guide must stretch from the dragged top (0) to the other's
    // bottom (360) to visibly connect them.
    rects.insert(other, rect(2.0, 300.0, 100.0, 60.0));

    let snap = graph_drag_snap(&rects, dragged, [0.0, 0.0], 8.0, 6.0);
    assert_eq!(snap.position[0], 2.0);
    let guide = snap
        .guides
        .iter()
        .find(|g| g.orientation == "vertical")
        .expect("a vertical alignment guide");
    assert_eq!(guide.position, 2.0);
    assert_eq!(guide.span_from, 0.0);
    assert_eq!(guide.span_to, 360.0);
}

#[test]
fn graph_drag_snap_excludes_the_dragged_element() {
    let dragged = GraphElementId::Node(rich_graph().nodes[0].id);
    let mut rects = BTreeMap::new();
    // The dragged rect's own left edge (200) is within threshold of the
    // desired left (205); if self-alignment were not excluded x would latch to
    // 200. With it excluded there is no other element, so x grid-snaps 205 ->
    // 208 and no guide is drawn.
    rects.insert(dragged, rect(200.0, 0.0, 100.0, 40.0));

    let snap = graph_drag_snap(&rects, dragged, [205.0, 0.0], 8.0, 6.0);
    assert_eq!(snap.position[0], 208.0);
    assert!(snap.guides.is_empty());
}

#[test]
fn graph_drag_snap_threshold_boundary_is_inclusive() {
    let graph = rich_graph();
    let dragged = GraphElementId::Node(graph.nodes[0].id);
    let other = GraphElementId::Group(graph.groups[0].id);
    let mut rects = BTreeMap::new();
    rects.insert(dragged, rect(0.0, 0.0, 100.0, 40.0));
    // Other's left edge sits exactly `threshold` (6) from the dragged left at
    // the desired x, and far away in y.
    rects.insert(other, rect(6.0, 500.0, 100.0, 40.0));

    // Exactly at the threshold: inclusive, so x snaps to the alignment.
    let at = graph_drag_snap(&rects, dragged, [0.0, 0.0], 8.0, 6.0);
    assert_eq!(at.position[0], 6.0);
    assert_eq!(at.guides.iter().filter(|g| g.orientation == "vertical").count(), 1);

    // One pixel further out (distance 7): no alignment, x grid-snaps -1 -> 0.
    let past = graph_drag_snap(&rects, dragged, [-1.0, 0.0], 8.0, 6.0);
    assert_eq!(past.position[0], 0.0);
    assert!(past.guides.iter().all(|g| g.orientation != "vertical"));
}
