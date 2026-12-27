//! Shared 2D skeletal viewport authoring overlay state published on
//! [`acacia_editor::state::EditorPanelSnapshot::extensions`] and consumed by
//! `SkeletonPicking2D`.

use glam::Vec2;

/// Active 2D skeletal authoring handle anchored to the World View move gizmo.
#[derive(Clone, Debug, PartialEq)]
pub enum SkeletonAuthoringTarget2D {
    BoneSetup {
        node_id: String,
        skeleton_asset_id: String,
        bone_index: u16,
        world_pos: Vec2,
    },
    FfdVertex {
        node_id: String,
        clip_asset_id: String,
        slot: u16,
        attachment: String,
        key_time: f32,
        vertex_index: u16,
        world_pos: Vec2,
    },
}

/// Interactive viewport stroke mode coalescing pointer drags into one undo step
/// emitted only on pointer release.
#[derive(Clone, Debug, PartialEq)]
pub enum SkeletonStrokeMode2D {
    WeightBrush {
        node_id: String,
        skin_asset_id: String,
        slot: u16,
        attachment: String,
        bone_index: u16,
        radius: f32,
        strength: f32,
    },
    FfdDrag {
        node_id: String,
        clip_asset_id: String,
        slot: u16,
        attachment: String,
        key_time: f32,
        vertex_index: u16,
        pixels_per_unit: f32,
    },
}

/// One brush dab recorded in memory during an active weight-painting drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkeletonWeightStrokeSample2D {
    pub position: Vec2,
    pub radius: f32,
    pub strength: f32,
}

/// Authoring overlay state published on [`EditorPanelSnapshot::extensions`] by
/// `SkeletonAuthoringSession2D` and read by `SkeletonPicking2D`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkeletonViewportOverlayState2D {
    pub node_id: String,
    pub selected_bone: Option<u16>,
    pub show_mesh_wireframe: bool,
    pub gizmo_target: Option<SkeletonAuthoringTarget2D>,
    pub stroke_mode: Option<SkeletonStrokeMode2D>,
}
