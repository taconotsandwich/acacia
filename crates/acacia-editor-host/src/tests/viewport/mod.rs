#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::world_to_cell;
#[cfg(feature = "editor-package-acacia-navigation3d")]
use crate::viewport_contract::ViewportViewMode;
#[cfg(feature = "editor-package-acacia-navigation3d")]
use crate::world_view::contribution_view::ContributionView;
#[cfg(feature = "editor-package-acacia-navigation3d")]
use crate::world_view::extensions::WorldViewSurface;
#[cfg(feature = "editor-package-acacia-tilemap")]
use glam::Vec2;

#[cfg(feature = "editor-package-acacia-tilemap")]
mod cell_geometry;
#[cfg(feature = "editor-package-acacia-navigation3d")]
mod navigation_overlay_tests;

#[test]
fn picking2d_geometry_is_split_from_picker_orchestration() {
    let picking_src = include_str!("../../viewport/picking2d.rs");
    let geometry_src = include_str!("../../viewport/picking2d_geometry.rs");

    assert!(
        !picking_src.contains("pub(super) fn world_to_cell("),
        "2D picker orchestration must not own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn world_to_cell("),
        "2D picking geometry module must own tilemap world-to-cell geometry"
    );
}
