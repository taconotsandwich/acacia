use super::*;
use acacia_core::AssetId;
#[cfg(feature = "rendering2d-test-support")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "rendering3d-test-support")]
use acacia_ecs::GlobalTransform3D;
use acacia_editor_test_support::world_view::{at, node_3d};
#[cfg(any(test, feature = "rendering2d-test-support"))]
use acacia_editor_test_support::world_view::{node_2d, test_world};
#[cfg(feature = "rendering3d-test-support")]
use acacia_light3d::PointLight3D;
#[cfg(any(
    feature = "rendering2d-test-support",
    feature = "rendering3d-test-support"
))]
use acacia_loader::Handle;
#[cfg(all(
    feature = "rendering2d-test-support",
    feature = "rendering3d-test-support"
))]
use acacia_material::{MaterialStore, UnlitMaterial};
#[cfg(feature = "rendering3d-test-support")]
use acacia_mesh::{Mesh, cube_mesh, encode_mesh};
use acacia_node::{NodeData, NodeFile, NodeHeader};
#[cfg(all(
    feature = "rendering2d-test-support",
    feature = "rendering3d-test-support"
))]
use acacia_render3d::components::MaterialId;
#[cfg(feature = "rendering3d-test-support")]
use acacia_render3d::components::{MeshFilter3D, MeshRenderer3D};
#[cfg(any(test, feature = "rendering2d-test-support"))]
use glam::Vec2;
use glam::{Quat, Vec3};
use uuid::Uuid;

/// Whether `entity`'s mesh renderer is drawn: present, enabled and on an
/// active entity.
#[cfg(feature = "rendering3d-test-support")]
pub fn draws_mesh(r: &ViewportRenderer, entity: Entity) -> bool {
    r.app
        .world
        .query_one::<&MeshRenderer3D, acacia_ecs::Active, ()>(entity)
        .is_some()
}

pub mod asset_hydration;
#[cfg(feature = "rendering3d-test-support")]
pub mod authoring_overlay;
#[cfg(feature = "rendering2d-test-support")]
pub mod canvas_picking;
pub mod capture;
pub mod display_and_camera;
pub mod first_frame;
pub mod gizmo;
pub mod import_catalog;
pub mod navigation_and_guides;
#[cfg(feature = "navigation3d-test-support")]
pub mod navigation_overlay_tests;
pub mod preview_markers;
#[cfg(test)]
pub mod runtime_transforms;
#[cfg(feature = "rendering2d-test-support")]
pub mod runtime_ui;
#[cfg(feature = "environment3d-test-support")]
pub mod scene_sky;
#[cfg(feature = "rendering2d-test-support")]
pub mod scene_view_2d;
pub mod scene_view_picking;
#[cfg(feature = "rendering2d-test-support")]
pub mod sprite_picking;
#[cfg(feature = "terrain2d-test-support")]
pub mod terrain2d;
#[cfg(feature = "terrain2d-test-support")]
pub mod terrain2d_picking;
pub mod texture_presentation;
#[cfg(feature = "tilemap-test-support")]
pub mod tile_picking;
#[cfg(feature = "tilemap3d-test-support")]
pub mod tilemap3d;
pub mod tool_drawing;
#[cfg(feature = "ui-test-support")]
mod ui_debug;

#[cfg(feature = "rendering2d-test-support")]
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;

#[path = "world_loading/canonical_fragment_tests/mod.rs"]
pub mod canonical_fragment_tests;

#[cfg(feature = "tilemap-test-support")]
use acacia_editor_test_support::rendering2d_fixtures::loaded_tileset_2d;
