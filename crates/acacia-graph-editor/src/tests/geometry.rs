use super::{GraphNodeBoxMetrics, GraphViewport};

#[test]
fn viewport_set_clamped_keeps_pan_and_clamps_zoom_to_bounds() {
    let mut viewport = GraphViewport::new([0.0, 0.0], 1.0);
    viewport.set_clamped([12.0, -34.0], 0.05, 0.2, 4.0);
    assert_eq!(viewport.pan, [12.0, -34.0]);
    assert_eq!(viewport.zoom, 0.2);

    viewport.set_clamped([50.0, 60.0], 9.0, 0.2, 4.0);
    assert_eq!(viewport.pan, [50.0, 60.0]);
    assert_eq!(viewport.zoom, 4.0);

    viewport.set_clamped([-8.0, 4.0], 1.5, 0.2, 4.0);
    assert_eq!(viewport.pan, [-8.0, 4.0]);
    assert_eq!(viewport.zoom, 1.5);
}

#[test]
fn node_box_metrics_computes_left_right_and_centered_port_anchors() {
    let metrics = GraphNodeBoxMetrics::new(48.0, 22.0);
    let position = [100.0, 200.0];
    let size = [216.0, 120.0];

    assert_eq!(metrics.port_anchor(position, size, false, Some(0)), [100.0, 248.0]);
    assert_eq!(metrics.port_anchor(position, size, true, Some(2)), [316.0, 292.0]);
    assert_eq!(metrics.port_anchor(position, size, true, None), [316.0, 260.0]);
    assert_eq!(metrics.port_anchor(position, size, false, None), [100.0, 260.0]);
}
