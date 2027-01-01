use acacia_core::engine::ToScript;
use acacia_core::{Aabb3D, Color, GizmoTool, NodePose3D, Rect, TransformSpace, Vector3};
use glam::{Quat, Vec2, Vec3};

use super::drag::{AXIS_SLIDER_LEN_PX, ROTATION_DISC_RADIUS_PX};
use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::style::{GizmoDepthMode, GizmoGroup, GizmoMarkerShape};
use crate::transform_gizmo::{
    GizmoCameraView, HOT_WIDTH_GAIN_PX, LINE_WIDTH_PX, TransformGizmoPalette, TransformGizmoPart, TransformGizmoState,
    draw_transform_gizmo_3d,
};

/// Hover, active and drag-guide visual state applied when drawing a handle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandleVisual {
    pub hovered: bool,
    pub active: bool,
    pub hovered_part: TransformGizmoPart,
    pub active_part: TransformGizmoPart,
    pub hovered_face: Option<u8>,
    pub active_face: Option<u8>,
    pub drag_start_pose: Option<NodePose3D>,
    pub drag_delta_angle: f32,
}

/// Draw a 3D position triad handle using the transform gizmo renderer and editor theme palette.
pub fn draw_position_handle(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    rotation: Quat,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let pose = NodePose3D::new(position.to_script(), rotation.normalize().to_script(), Vector3::ONE);
    let state = TransformGizmoState {
        tool: GizmoTool::Move,
        space: TransformSpace::Local,
        hovered: visual.hovered_part,
        active: visual.active_part,
        pose,
        start_pose: visual.drag_start_pose.unwrap_or(pose),
        drag_active: visual.active,
        ..Default::default()
    };
    draw_transform_gizmo_3d(gizmos, &state, camera, palette);
}

/// Draw a 3D rotation triad handle using the transform gizmo renderer and editor theme palette.
pub fn draw_rotation_handle(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    rotation: Quat,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let pose = NodePose3D::new(position.to_script(), rotation.normalize().to_script(), Vector3::ONE);
    let state = TransformGizmoState {
        tool: GizmoTool::Rotate,
        space: TransformSpace::Local,
        hovered: visual.hovered_part,
        active: visual.active_part,
        pose,
        start_pose: visual.drag_start_pose.unwrap_or(pose),
        drag_delta_angle: visual.drag_delta_angle,
        drag_active: visual.active,
        ..Default::default()
    };
    draw_transform_gizmo_3d(gizmos, &state, camera, palette);
}

/// Draw a 3D scale triad handle using the transform gizmo renderer and editor theme palette.
pub fn draw_scale_handle(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let pose = NodePose3D::new(
        position.to_script(),
        rotation.normalize().to_script(),
        scale.to_script(),
    );
    let state = TransformGizmoState {
        tool: GizmoTool::Scale,
        space: TransformSpace::Local,
        hovered: visual.hovered_part,
        active: visual.active_part,
        pose,
        start_pose: visual.drag_start_pose.unwrap_or(pose),
        drag_active: visual.active,
        ..Default::default()
    };
    draw_transform_gizmo_3d(gizmos, &state, camera, palette);
}

/// Draw a 3D single-axis linear slider handle.
pub fn draw_axis_slider(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    direction: Vec3,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let axis = direction.try_normalize().unwrap_or(Vec3::Y);
    let len = camera.dp_scale_at(position, AXIS_SLIDER_LEN_PX);
    let base = color.unwrap_or_else(|| axis_default_color(axis, palette));
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let width = line_width(visual.active || visual.hovered, camera);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    let mut gizmos = gizmos.with_line_width(width);
    gizmos.arrow(
        position.to_script(),
        (position + axis * len).to_script(),
        len * 0.20,
        draw_color,
    );
}

/// Draw a 3D free-move marker handle.
#[allow(clippy::too_many_arguments)]
pub fn draw_free_move_3d(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    size_px: f32,
    shape: GizmoMarkerShape,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    gizmos.marker(position.to_script(), camera.px(size_px), shape, draw_color);
}

/// Draw a 3D spherical radius handle.
#[allow(clippy::too_many_arguments)]
pub fn draw_radius_3d(
    gizmos: &mut Gizmos3D,
    center: Vec3,
    radius: f32,
    axis: Vec3,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let dir = axis.try_normalize().unwrap_or(Vec3::X);
    let r = radius.max(0.01);
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.wire_sphere(center.to_script(), r, base);
    let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    overlay.marker(
        (center + dir * r).to_script(),
        camera.px(9.0),
        GizmoMarkerShape::Square,
        draw_color,
    );
}

/// Draw a 3D rotation disc handle about `axis`.
pub fn draw_rotation_disc(
    gizmos: &mut Gizmos3D,
    center: Vec3,
    axis: Vec3,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let n = axis.try_normalize().unwrap_or(Vec3::Y);
    let r = camera.dp_scale_at(center, ROTATION_DISC_RADIUS_PX);
    let base = color.unwrap_or_else(|| axis_default_color(n, palette));
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let width = line_width(visual.active || visual.hovered, camera);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    let mut gizmos = gizmos.with_line_width(width);
    gizmos.circle(center.to_script(), n.to_script(), r, draw_color);
}

/// Draw a 3D AABB bounds box and its 6 face midpoint knobs.
pub fn draw_bounds_3d(
    gizmos: &mut Gizmos3D,
    bounds: Aabb3D,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let center = bounds.center();
    let min = bounds.min();
    let max = bounds.max();
    let faces = [
        (0_u8, Vec3::new(min.x, center.y, center.z)),
        (1, Vec3::new(max.x, center.y, center.z)),
        (2, Vec3::new(center.x, min.y, center.z)),
        (3, Vec3::new(center.x, max.y, center.z)),
        (4, Vec3::new(center.x, center.y, min.z)),
        (5, Vec3::new(center.x, center.y, max.z)),
    ];
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.aabb(bounds, base);
    let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    for (idx, pt) in faces {
        let dc = handle_color(
            base,
            visual.active && visual.active_face == Some(idx),
            visual.hovered && visual.hovered_face == Some(idx),
            palette,
        );
        overlay.marker(pt.to_script(), camera.px(8.0), GizmoMarkerShape::Square, dc);
    }
}

/// Draw a 3D marker button handle.
#[allow(clippy::too_many_arguments)]
pub fn draw_button_3d(
    gizmos: &mut Gizmos3D,
    position: Vec3,
    size_px: f32,
    shape: GizmoMarkerShape,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    gizmos.marker(position.to_script(), camera.px(size_px), shape, draw_color);
}

/// Draw a 2D free-move marker handle.
#[allow(clippy::too_many_arguments)]
pub fn draw_free_move_2d(
    gizmos: &mut Gizmos2D,
    position: Vec2,
    size_px: f32,
    shape: GizmoMarkerShape,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.marker(position.to_script(), camera.px(size_px), shape, draw_color);
}

/// Draw a 2D radial distance handle.
pub fn draw_radius_2d(
    gizmos: &mut Gizmos2D,
    center: Vec2,
    radius: f32,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let r = radius.max(0.01);
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.circle(center.to_script(), r, base);
    gizmos.marker(
        (center + Vec2::X * r).to_script(),
        camera.px(9.0),
        GizmoMarkerShape::Square,
        draw_color,
    );
}

/// Draw a 2D bounds rectangle and its 4 edge midpoint knobs.
pub fn draw_bounds_2d(
    gizmos: &mut Gizmos2D,
    bounds: Rect,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let c = bounds.center();
    let min = bounds.min();
    let max = bounds.max();
    let edges = [
        (0_u8, Vec2::new(min.x, c.y)),
        (1, Vec2::new(max.x, c.y)),
        (2, Vec2::new(c.x, min.y)),
        (3, Vec2::new(c.x, max.y)),
    ];
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.aabb(bounds, base);
    for (idx, pt) in edges {
        let dc = handle_color(
            base,
            visual.active && visual.active_face == Some(idx),
            visual.hovered && visual.hovered_face == Some(idx),
            palette,
        );
        gizmos.marker(pt.to_script(), camera.px(8.0), GizmoMarkerShape::Square, dc);
    }
}

/// Draw a 2D marker button handle.
#[allow(clippy::too_many_arguments)]
pub fn draw_button_2d(
    gizmos: &mut Gizmos2D,
    position: Vec2,
    size_px: f32,
    shape: GizmoMarkerShape,
    color: Option<Color>,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
    visual: HandleVisual,
) {
    let base = color.unwrap_or(palette.rect_border);
    let draw_color = handle_color(base, visual.active, visual.hovered, palette);
    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    gizmos.marker(position.to_script(), camera.px(size_px), shape, draw_color);
}

/// A handle's color: the palette's active color while dragged, `base` as the
/// palette hovers it under the pointer, otherwise `base`.
pub(crate) fn handle_color(base: Color, active: bool, hovered: bool, palette: &TransformGizmoPalette) -> Color {
    if active {
        palette.active
    } else if hovered {
        palette.hovered(base)
    } else {
        base
    }
}

fn axis_default_color(axis: Vec3, palette: &TransformGizmoPalette) -> Color {
    let abs = axis.abs();
    if abs.x > 0.99 {
        palette.axis_x
    } else if abs.y > 0.99 {
        palette.axis_y
    } else if abs.z > 0.99 {
        palette.axis_z
    } else {
        palette.rect_border
    }
}

fn line_width(hot: bool, camera: &GizmoCameraView) -> f32 {
    camera.px(if hot {
        LINE_WIDTH_PX + HOT_WIDTH_GAIN_PX
    } else {
        LINE_WIDTH_PX
    })
}
