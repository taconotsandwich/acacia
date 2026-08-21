#[test]
fn drawing_facade_keeps_rendering_domains_split() {
    let facade = include_str!("../../../viewport/drawing.rs");
    let facade_exports = facade.split("#[cfg(test)]").next().unwrap();
    let grid = include_str!("../../../viewport/drawing_grid2d.rs");
    let pixels = include_str!("../../../viewport/drawing_pixels.rs");
    let projection = include_str!("../../../viewport/drawing_projection.rs");

    for module in ["mod grid2d;", "mod pixels;", "mod projection;"] {
        assert!(
            facade.contains(module),
            "drawing facade must declare `{module}`"
        );
    }
    for token in [
        "fn draw_editor_2d_grid",
        "fn blend_pixel",
        "fn project_world_point",
    ] {
        assert!(
            !facade_exports.contains(token),
            "drawing facade must not own `{token}`"
        );
    }
    assert!(grid.contains("fn draw_editor_2d_grid"));
    assert!(pixels.contains("fn blend_pixel"));
    assert!(projection.contains("fn project_world_point"));
}
