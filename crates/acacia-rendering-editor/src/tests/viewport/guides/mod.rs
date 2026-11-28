#[test]
fn guide_2d_and_3d_helpers_are_split_from_dispatch() {
    let viewport_root = include_str!("../../../viewport.rs");
    let dispatch = include_str!("../../../viewport/guides.rs");
    let dispatch_exports = dispatch.split("#[cfg(test)]").next().unwrap();
    let guides2d = include_str!("../../../viewport/guides2d.rs");
    let guides3d = include_str!("../../../viewport/guides3d.rs");

    for module in ["mod guides2d;", "mod guides3d;"] {
        assert!(
            viewport_root.contains(module),
            "viewport module graph must declare `{module}`"
        );
    }
    for token in ["fn draw_canvas2d_rect", "fn draw_polyline_2d"] {
        assert!(guides2d.contains(token), "guides2d must own `{token}`");
        assert!(
            !dispatch_exports.contains(token),
            "guides dispatch must not own `{token}`"
        );
    }
    assert!(
        guides3d.contains("fn editor_view_projection_3d"),
        "guides3d must own `fn editor_view_projection_3d`"
    );
    for token in [
        "fn editor_view_projection_3d",
        "fn draw_camera3d_frustum",
        "fn draw_light_guides",
    ] {
        assert!(
            !dispatch_exports.contains(token),
            "guides dispatch must not own `{token}`"
        );
    }
}
