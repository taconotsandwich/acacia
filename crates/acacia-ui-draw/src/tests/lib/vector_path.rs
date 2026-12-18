#[test]
pub(crate) fn authored_path_repaints_after_attribute_changes_and_keeps_canvas_state() {
    crate::test_support::vector_path::authored_path_repaints_after_attribute_changes_and_keeps_canvas_state();
}

/// `fill` paints the inside of the path by `fill-rule`, and the stroke is
/// drawn after it so it lies on top; a path with no fill is a stroke alone.
#[test]
pub(crate) fn a_filled_path_paints_its_inside_under_its_stroke() {
    crate::test_support::vector_path::a_filled_path_paints_its_inside_under_its_stroke();
}

#[test]
pub(crate) fn a_default_svg_path_fills_black_with_no_stroke() {
    crate::test_support::vector_path::a_default_svg_path_fills_black_with_no_stroke();
}

#[test]
fn svg_viewbox_scales_and_centers_shapes_with_xmid_ymid_meet() {
    let doc = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
svg { display: block; width: 100px; height: 100px; }
</style></head><body>
<svg viewBox="10 0 20 10"><rect x="10" y="0" width="20" height="10" fill="#00ff00"></rect></svg>
</body></html>"##;
    let (mut world, _entity) = super::input_canvas(doc, 200, 200);
    super::ui_paint_system(&mut world);

    let list = world.resource::<super::UIDrawList>();
    assert!(!list.path_vertices.is_empty());
    let bounds = crate::path::bounds(&list.path_vertices).expect("rect path bounds");
    // 20x10 viewBox inside 100x100 viewport scales by 5x -> 100x50 centered at y=25 (+ 1px AA fringe).
    assert!(bounds[0] >= -1.5 && bounds[0] <= 0.5, "x={}", bounds[0]);
    assert!((bounds[1] - 24.0).abs() <= 1.5, "y={}", bounds[1]);
    assert!((bounds[2] - 102.0).abs() <= 2.5, "w={}", bounds[2]);
    assert!((bounds[3] - 52.0).abs() <= 2.5, "h={}", bounds[3]);
    assert!(
        list.path_vertices
            .iter()
            .all(|v| (v.color[1] - 1.0).abs() < 1e-4 && v.color[0] == 0.0)
    );
}

#[test]
fn svg_circle_line_and_rect_convert_to_paths_at_mount() {
    let doc = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
svg { display: block; width: 48px; height: 48px; }
</style></head><body>
<svg viewBox="0 0 24 24">
  <circle id="c" cx="12" cy="12" r="5" fill="#ff0000"></circle>
  <line id="l" x1="2" y1="2" x2="22" y2="2"></line>
  <rect id="r" x="2" y="14" width="20" height="8" rx="2" fill="#0000ff"></rect>
</svg>
</body></html>"##;
    let (mut world, entity) = super::input_canvas(doc, 100, 100);
    super::ui_paint_system(&mut world);

    let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
    let state = store.get(entity).expect("mounted document");
    let view = state.view();
    let circle_idx = view
        .live_nodes()
        .find_map(|live| (live.node().tag == "circle").then_some(live.index()))
        .expect("circle node");
    let line_idx = view
        .live_nodes()
        .find_map(|live| (live.node().tag == "line").then_some(live.index()))
        .expect("line node");
    let rect_idx = view
        .live_nodes()
        .find_map(|live| (live.node().tag == "rect").then_some(live.index()))
        .expect("rect node");
    assert!(view.svg_path(circle_idx).is_some_and(|d| d.starts_with("M 7 12")));
    assert_eq!(view.svg_path(line_idx), Some("M 2 2 L 22 2"));
    assert!(view.svg_path(rect_idx).is_some_and(|d| d.contains("A 2 2")));

    let list = world.resource::<super::UIDrawList>();
    assert!(
        list.path_vertices
            .iter()
            .any(|v| (v.color[0] - 1.0).abs() < 1e-4 && v.color[2] == 0.0)
    );
    assert!(
        list.path_vertices
            .iter()
            .any(|v| (v.color[2] - 1.0).abs() < 1e-4 && v.color[0] == 0.0)
    );
}

#[test]
fn svg_presentation_attributes_are_beaten_by_any_css_rule() {
    let doc = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
svg { display: block; width: 40px; height: 40px; }
* { fill: #0000ff; }
</style></head><body>
<svg viewBox="0 0 10 10"><rect x="0" y="0" width="10" height="10" fill="#ff0000"></rect></svg>
</body></html>"##;
    let (mut world, _entity) = super::input_canvas(doc, 100, 100);
    super::ui_paint_system(&mut world);

    let list = world.resource::<super::UIDrawList>();
    assert!(!list.path_vertices.is_empty());
    assert!(
        list.path_vertices
            .iter()
            .all(|v| (v.color[2] - 1.0).abs() < 1e-4 && v.color[0] == 0.0),
        "universal CSS rule `*` must beat presentation attribute `fill`"
    );
}

#[test]
fn svg_viewbox_centers_narrow_content_horizontally_when_height_constrained() {
    let doc = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; width: 100%; height: 100%; }
svg { display: block; width: 100px; height: 100px; }
</style></head><body>
<svg viewBox="0 0 10 20"><rect x="0" y="0" width="10" height="20" fill="#00ff00"></rect></svg>
</body></html>"##;
    let (mut world, _entity) = super::input_canvas(doc, 200, 200);
    super::ui_paint_system(&mut world);

    let list = world.resource::<super::UIDrawList>();
    let bounds = crate::path::bounds(&list.path_vertices).expect("rect path bounds");
    // 10x20 viewBox inside 100x100 viewport scales by 5x -> 50x100 centered at x=25 (+ 1px AA fringe).
    assert!(
        (bounds[0] - 24.5).abs() <= 1.0,
        "expected centered x near 24.5, got {}",
        bounds[0]
    );
    assert!(
        (bounds[2] - 51.0).abs() <= 2.0,
        "expected width near 51, got {}",
        bounds[2]
    );
}
