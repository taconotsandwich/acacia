#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::gizmo_2d::{EDITOR_GIZMO_2D_X, EDITOR_GIZMO_2D_Y};
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
use super::picking2d_geometry::canvas2d_world_hit;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::picking2d_geometry::sprite_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::world_to_cell;
use super::*;
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_light3d::{DirectionalLight3D, PointLight3D};
use acacia_loader::{AssetEvent, Handle};
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, encode_mesh, plane_mesh, sphere_mesh, LodLevel, Mesh};
use acacia_node::{NodeData, NodeFile, NodeHeader};
use acacia_render3d::components::{MaterialId, MeshFilter3D, MeshRenderer3D};
use glam::{Quat, Vec3};
use uuid::Uuid;

use super::grid::{
    build_grid_mesh, EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER, EDITOR_GRID_HALF_EXTENT,
    EDITOR_GRID_LINE_COUNT, EDITOR_GRID_LINE_THICKNESS, EDITOR_GRID_MINOR_COLOR,
    EDITOR_GRID_X_AXIS_COLOR, EDITOR_GRID_Z_AXIS_COLOR,
};

fn at(position: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

fn test_world(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes,
    }
}

fn node_2d(id: Uuid, position: [f32; 2]) -> NodeData {
    NodeData {
        id,
        name: "Node2D".into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(TransformData2D {
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        }),
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn node_3d(id: Uuid, position: [f32; 3]) -> NodeData {
    NodeData {
        id,
        name: "Node3D".into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// Whether `entity`'s mesh renderer is drawn: present, enabled and on an
/// active entity.
fn draws_mesh(r: &ViewportRenderer, entity: Entity) -> bool {
    r.app
        .world
        .query_one::<&MeshRenderer3D, acacia_ecs::Active, ()>(entity)
        .is_some()
}

mod asset_hydration;
mod authoring_overlay;
mod canvas_picking;
mod capture;
#[cfg(feature = "editor-package-acacia-tilemap")]
mod cell_geometry;
mod display_and_camera;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
mod first_frame;
mod gizmo;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
mod import_catalog;
mod navigation_and_guides;
mod runtime_transforms;
mod runtime_ui;
#[cfg(all(
    feature = "editor-package-acacia-environment3d",
    feature = "editor-package-acacia-rendering2d"
))]
mod scene_sky;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
mod scene_view_2d;
mod scene_view_picking;
mod sprite_picking;
#[cfg(feature = "editor-package-acacia-terrain2d")]
mod terrain2d_picking;
mod texture_presentation;
#[cfg(feature = "editor-package-acacia-tilemap")]
mod tile_picking;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
mod tilemap3d;
mod tool_drawing;
mod ui_selection;

use canvas_picking::world_to_pixel;
use gizmo::node_at;
#[cfg(feature = "editor-package-acacia-tilemap")]
use runtime_ui::loaded_tileset_2d;
use runtime_ui::{
    drive_preview_ui_systems, loaded_atlas_2d, loaded_sprite_2d, loaded_ui_document,
    preview_canvas_state, preview_dom_index, preview_normalized_center, screen_camera_canvas,
    screen_space_canvas, spawn_sprite_node, unloaded_sprite_2d, world_space_canvas,
    PREVIEW_PICK_FIXTURE,
};

#[cfg(all(
    feature = "editor-package-acacia-terrain2d",
    feature = "editor-package-acacia-ui"
))]
mod terrain2d;
