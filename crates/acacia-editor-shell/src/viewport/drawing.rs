#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "drawing_grid2d.rs"]
mod grid2d;
#[path = "drawing_pixels.rs"]
mod pixels;
#[path = "drawing_projection.rs"]
mod projection;

#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use grid2d::draw_editor_2d_grid;
pub(super) use pixels::{clear_rgba_rect, draw_line, restore_rgba_rect};
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use pixels::{draw_cross, draw_polyline};
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use pixels::{draw_projected_polyline, draw_screen_rect};
pub(super) use projection::project_world_point;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use projection::scale_screen_rect;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
pub(super) use projection::screen_rect_from_world_rect;
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use projection::world_point_to_screen_2d;

#[cfg(test)]
mod tests {
    #[test]
    fn drawing_facade_keeps_rendering_domains_split() {
        let facade = include_str!("drawing.rs");
        let facade_exports = facade.split("#[cfg(test)]").next().unwrap();
        let grid = include_str!("drawing_grid2d.rs");
        let pixels = include_str!("drawing_pixels.rs");
        let projection = include_str!("drawing_projection.rs");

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
}
