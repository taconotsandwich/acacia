#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::world_to_cell;
use super::picking2d_geometry::{canvas2d_world_hit, sprite_world_hit};
use crate::viewport_contract::ViewportViewMode;
use crate::world_view::extensions::WorldViewSurface;
use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_editor::play::PlayUiCanvasSnapshot;
use acacia_editor_test_support::ui_fixtures::{
    PREVIEW_PICK_FIXTURE, approx2, approx4, drive_preview_ui_systems, loaded_ui_document,
    preview_canvas_state, preview_element_rect, preview_normalized_center, screen_space_canvas,
    world_space_canvas,
};
use acacia_loader::Handle;
use glam::Vec2;
use uuid::Uuid;

mod contribution_view;
use contribution_view::ContributionView;
mod canvas_picking;
#[cfg(feature = "editor-package-acacia-tilemap")]
mod cell_geometry;
#[cfg(feature = "editor-package-acacia-navigation3d")]
mod navigation_overlay_tests;
mod runtime_ui;
mod ui_selection;
