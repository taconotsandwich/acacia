use acacia_core::engine::{ToGlam, ToScript, script_slice};
use core::f32::consts::PI;

use acacia_core::{
    Color, GizmoPivotMode, GizmoTool, NodePose2D, NodePose3D, TransformSpace, Vector2, Vector3, Vector4,
};
use glam::camera::rh::proj::directx::{orthographic, perspective};
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::style::{GizmoDepthMode, GizmoGroup};

pub(crate) mod helpers;
pub(crate) mod rect;

/// Camera projection and viewport metrics shared by 2D/3D transform gizmos and handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoCameraView {
    pub position: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub right: Vec3,
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub viewport_size: Vec2,
    pub orthographic: bool,
    pub ortho_world_height: f32,
    pub fov_y_rad: f32,
    /// Viewport pixels per logical pixel. Every pixel size the gizmos and
    /// handles take (lengths, line widths, markers, hit radii) is logical.
    pub scale_factor: f32,
}

impl GizmoCameraView {
    /// Construct a perspective camera view matching Acacia's right-handed DirectX depth convention.
    #[must_use]
    pub fn perspective(
        position: Vec3,
        target: Vec3,
        up_hint: Vec3,
        fov_y_rad: f32,
        viewport_size: Vec2,
        near: f32,
        far: f32,
    ) -> Self {
        let size = viewport_size.max(Vec2::ONE);
        let forward = (target - position).try_normalize().unwrap_or(Vec3::NEG_Z);
        let right = forward.cross(up_hint).try_normalize().unwrap_or(Vec3::X);
        let up = right.cross(forward).normalize();
        let view = look_at_mat4(position, position + forward, up);
        let proj = perspective(fov_y_rad, size.x / size.y, near.max(1e-4), far.max(near + 1.0));
        let view_proj = proj * view;
        Self {
            position,
            forward,
            up,
            right,
            view_proj,
            inv_view_proj: view_proj.inverse(),
            viewport_size: size,
            orthographic: false,
            ortho_world_height: 10.0,
            fov_y_rad,
            scale_factor: 1.0,
        }
    }

    /// Construct a perspective camera view from an explicit view-projection matrix and basis vectors.
    #[must_use]
    pub fn from_view_proj(
        position: Vec3,
        forward: Vec3,
        up: Vec3,
        view_proj: Mat4,
        viewport_size: Vec2,
        fov_y_rad: f32,
    ) -> Self {
        let size = viewport_size.max(Vec2::ONE);
        let fwd = forward.try_normalize().unwrap_or(Vec3::NEG_Z);
        let right = fwd.cross(up).try_normalize().unwrap_or(Vec3::X);
        let ortho_up = right.cross(fwd).try_normalize().unwrap_or(Vec3::Y);
        Self {
            position,
            forward: fwd,
            up: ortho_up,
            right,
            view_proj,
            inv_view_proj: view_proj.inverse(),
            viewport_size: size,
            orthographic: false,
            ortho_world_height: 10.0,
            fov_y_rad,
            scale_factor: 1.0,
        }
    }

    /// Construct a 2D orthographic camera view looking along `-Z` with `+Y` up.
    #[must_use]
    pub fn orthographic_2d(center: Vec2, ortho_world_height: f32, viewport_size: Vec2) -> Self {
        let size = viewport_size.max(Vec2::ONE);
        let aspect = size.x / size.y;
        let half_h = (ortho_world_height * 0.5).max(1e-3);
        let half_w = half_h * aspect;
        let depth = acacia_core::engine::VIEW_2D_DEPTH;
        let pos = Vec3::new(center.x, center.y, depth);
        let view = look_at_mat4(pos, Vec3::new(center.x, center.y, 0.0), Vec3::Y);
        let proj = orthographic(-half_w, half_w, -half_h, half_h, 0.0, 2.0 * depth);
        let view_proj = proj * view;
        Self {
            position: pos,
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            right: Vec3::X,
            view_proj,
            inv_view_proj: view_proj.inverse(),
            viewport_size: size,
            orthographic: true,
            ortho_world_height: half_h * 2.0,
            fov_y_rad: 0.0,
            scale_factor: 1.0,
        }
    }

    /// This view drawing `scale_factor` viewport pixels per logical pixel; a
    /// factor that is not finite and positive keeps one.
    #[must_use]
    pub fn with_scale_factor(mut self, scale_factor: f32) -> Self {
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        self
    }

    /// `logical_px` logical pixels in viewport pixels.
    #[must_use]
    pub fn px(&self, logical_px: f32) -> f32 {
        logical_px * self.scale_factor
    }

    /// Convert a world-space point into top-left pixel coordinates, returning `None` outside depth `[0, 1]`.
    #[must_use]
    pub fn world_to_screen(&self, world_pos: Vec3) -> Option<Vec2> {
        let clip = self.view_proj * world_pos.extend(1.0);
        if clip.w <= 1e-5 || clip.z < 0.0 || clip.z > clip.w {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if !ndc.x.is_finite() || !ndc.y.is_finite() {
            return None;
        }
        Some(Vec2::new(
            (ndc.x + 1.0) * 0.5 * self.viewport_size.x,
            (1.0 - ndc.y) * 0.5 * self.viewport_size.y,
        ))
    }

    /// Compute world-space ray `(origin, unit_dir)` passing through top-left `cursor_px`.
    #[must_use]
    pub fn screen_ray(&self, cursor_px: Vec2) -> (Vec3, Vec3) {
        let ndc_x = (2.0 * cursor_px.x / self.viewport_size.x.max(1.0)) - 1.0;
        let ndc_y = 1.0 - (2.0 * cursor_px.y / self.viewport_size.y.max(1.0));
        let near_clip = self.inv_view_proj * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let near_pt = near_clip.truncate() / near_clip.w.max(1e-6);
        if !self.orthographic && self.fov_y_rad > 0.0 {
            let tan_half = (self.fov_y_rad * 0.5).tan();
            let aspect = self.viewport_size.x.max(1.0) / self.viewport_size.y.max(1.0);
            let offset = self.forward + self.right * (ndc_x * tan_half * aspect) + self.up * (ndc_y * tan_half);
            let dir = offset.try_normalize().unwrap_or(self.forward);
            let near_dist = if near_pt.is_finite() {
                (near_pt - self.position).dot(self.forward).max(0.0)
            } else {
                0.0
            };
            return (self.position + offset * near_dist, dir);
        }
        let far_clip = self.inv_view_proj * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        let far_pt = far_clip.truncate() / far_clip.w.max(1e-6);
        let dir = (far_pt - near_pt).try_normalize().unwrap_or(self.forward);
        (near_pt, dir)
    }

    /// World-space size corresponding to `target_px` logical pixels at `world_pos`.
    #[must_use]
    pub fn dp_scale_at(&self, world_pos: Vec3, target_px: f32) -> f32 {
        let vh = self.viewport_size.y.max(1.0);
        let world_per_px = if self.orthographic {
            self.ortho_world_height / vh
        } else {
            let depth = (world_pos - self.position).dot(self.forward).abs().max(0.05);
            (2.0 * (self.fov_y_rad * 0.5).tan() * depth) / vh
        };
        (world_per_px * self.px(target_px)).max(1e-3)
    }

    /// Closest point on infinite line `(origin, axis_dir)` to the cursor ray.
    #[must_use]
    pub fn project_onto_axis(&self, cursor_px: Vec2, origin: Vec3, axis_dir: Vec3) -> Vec3 {
        let dir = axis_dir.try_normalize().unwrap_or(Vec3::X);
        let (ray_o, ray_d) = self.screen_ray(cursor_px);
        let ray_origin = if !self.orthographic && self.fov_y_rad > 0.0 {
            self.position
        } else {
            ray_o
        };
        let w0 = ray_origin - origin;
        let a = ray_d.dot(ray_d);
        let b = ray_d.dot(dir);
        let c = dir.dot(dir);
        let d = ray_d.dot(w0);
        let e = dir.dot(w0);
        let denom = a * c - b * b;
        if denom.abs() < 1e-8 {
            return origin + dir * (e / c.max(1e-6));
        }
        let s = (a * e - b * d) / denom;
        origin + dir * s
    }

    /// Intersect cursor ray with plane `(plane_origin, normal)`.
    #[must_use]
    pub fn project_onto_plane(&self, cursor_px: Vec2, plane_origin: Vec3, normal: Vec3) -> Option<Vec3> {
        let n = normal.try_normalize()?;
        let (ray_o, ray_d) = self.screen_ray(cursor_px);
        let origin = if !self.orthographic && self.fov_y_rad > 0.0 {
            self.position
        } else {
            ray_o
        };
        let denom = ray_d.dot(n);
        if denom.abs() < 1e-5 {
            return None;
        }
        let t = (plane_origin - origin).dot(n) / denom;
        if t < 0.0 && !self.orthographic {
            return None;
        }
        Some(origin + ray_d * t)
    }
}

/// Interactive handle part identified by transform gizmo hit-testing and drawing.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransformGizmoPart {
    #[default]
    None = 0,
    AxisX = 1,
    AxisY = 2,
    AxisZ = 3,
    PlaneXY = 4,
    PlaneXZ = 5,
    PlaneYZ = 6,
    Uniform = 7,
    ScreenRotate = 8,
    RectCorner(u8) = 9,
    RectEdge(u8) = 10,
    RectCenter = 11,
    RotateX = 12,
    RotateY = 13,
    RotateZ = 14,
    ScaleX = 15,
    ScaleY = 16,
    ScaleZ = 17,
}

/// Width of the gizmo's axis lines and rotate rings, in logical pixels.
pub(crate) const LINE_WIDTH_PX: f32 = 2.0;
/// Width a hovered or dragged axis or ring gains.
pub(crate) const HOT_WIDTH_GAIN_PX: f32 = 1.0;
/// Width of the plane handles' outlines, the screen ring, the rect tool's
/// border and the drag guide.
pub(crate) const THIN_LINE_WIDTH_PX: f32 = 1.5;
/// Opacity of a plane handle's outline in its color.
pub(crate) const PLANE_OUTLINE_ALPHA: f32 = 0.9;
/// The drag guide's dash and gap length.
pub(crate) const GUIDE_DASH_PX: f32 = 4.0;

/// Color token palette used when rendering the unified transform gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformGizmoPalette {
    pub axis_x: Color,
    pub axis_y: Color,
    pub axis_z: Color,
    pub plane_xy: Color,
    pub plane_xz: Color,
    pub plane_yz: Color,
    pub screen_ring: Color,
    pub uniform_cube: Color,
    pub rect_border: Color,
    /// How far a hovered part's color moves toward white, mixed in oklab.
    pub hover_white_mix: f32,
    pub active: Color,
    pub locked: Color,
    pub ghost: Color,
    pub guide: Color,
    pub delta_fill: Color,
}

/// The editor theme's viewport colors: the axis colors, `--text`, its
/// dimmer steps and the accent.
impl Default for TransformGizmoPalette {
    fn default() -> Self {
        Self {
            axis_x: srgb(0xff, 0x6b, 0x6b, 1.0),
            axis_y: srgb(0x7b, 0xd8, 0x8f, 1.0),
            axis_z: srgb(0x6c, 0xb6, 0xff, 1.0),
            plane_xy: srgb(0x6c, 0xb6, 0xff, 0.22),
            plane_xz: srgb(0x7b, 0xd8, 0x8f, 0.22),
            plane_yz: srgb(0xff, 0x6b, 0x6b, 0.22),
            screen_ring: srgb(0xa8, 0xa5, 0xb2, 0.85),
            uniform_cube: srgb(0xec, 0xec, 0xf2, 0.95),
            rect_border: srgb(0x6e, 0x94, 0xcc, 0.95),
            hover_white_mix: 0.35,
            active: srgb(0xec, 0xec, 0xf2, 1.0),
            locked: srgb(0x6f, 0x6c, 0x7a, 0.55),
            ghost: srgb(0xec, 0xec, 0xf2, 0.28),
            guide: srgb(0xec, 0xec, 0xf2, 0.65),
            delta_fill: srgb(0x6e, 0x94, 0xcc, 0.22),
        }
    }
}

/// An sRGB color from byte channels at `alpha`.
fn srgb(red: u8, green: u8, blue: u8, alpha: f32) -> Color {
    let channel = |value: u8| f32::from(value) / 255.0;
    acacia_core::engine::color(channel(red), channel(green), channel(blue), alpha)
}

impl TransformGizmoPalette {
    /// `base` as a hovered part draws it: moved `hover_white_mix` of the way
    /// toward white in oklab, keeping its opacity.
    #[must_use]
    pub fn hovered(&self, base: Color) -> Color {
        let linear = base.to_linear();
        let [lightness, a, b] = helpers::linear_to_oklab([linear.x, linear.y, linear.z]);
        let mix = self.hover_white_mix.clamp(0.0, 1.0);
        let [red, green, blue] =
            helpers::oklab_to_linear([lightness + (1.0 - lightness) * mix, a * (1.0 - mix), b * (1.0 - mix)]);
        Color::from_linear(Vector4::new(red, green, blue, base.a()))
    }
}

/// Transform snapping specification shared across editor tools and gizmo math.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoSnapSpec {
    pub enabled: bool,
    pub move_step: f32,
    pub rotate_rad: f32,
    pub scale_step: f32,
}

impl Default for GizmoSnapSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            move_step: 0.5,
            rotate_rad: 15.0_f32.to_radians(),
            scale_step: 0.1,
        }
    }
}

/// Complete visual & interaction state required to render a transform manipulator.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TransformGizmoState {
    pub tool: GizmoTool,
    pub space: TransformSpace,
    pub pivot_mode: GizmoPivotMode,
    pub snap: GizmoSnapSpec,
    pub hovered: TransformGizmoPart,
    pub active: TransformGizmoPart,
    pub pose: NodePose3D,
    pub start_pose: NodePose3D,
    pub drag_delta_angle: f32,
    pub drag_active: bool,
    pub locked_axes: [bool; 3],
    pub rect_size: Option<Vec2>,
    pub rect_offset: Vec2,
}

/// Compute local or global unit basis vectors `(x, y, z)`.
#[must_use]
pub fn gizmo_basis(rotation: Quat, space: TransformSpace) -> (Vec3, Vec3, Vec3) {
    match space {
        TransformSpace::Global => (Vec3::X, Vec3::Y, Vec3::Z),
        TransformSpace::Local => (
            (rotation * Vec3::X).normalize(),
            (rotation * Vec3::Y).normalize(),
            (rotation * Vec3::Z).normalize(),
        ),
    }
}

/// Compute camera-facing octant signs `(+1 or -1)` along `(x, y, z)` so planar squares never overlap stems.
#[must_use]
pub fn octant_signs(origin: Vec3, camera_pos: Vec3, x: Vec3, y: Vec3, z: Vec3) -> (f32, f32, f32) {
    let to_cam = camera_pos - origin;
    let s = |axis: Vec3| if to_cam.dot(axis) >= 0.0 { 1.0 } else { -1.0 };
    (s(x), s(y), s(z))
}

/// Smoothly fade an axis handle when viewed nearly head-on (`smoothstep(0.08, 0.25, |cross|)`).
#[must_use]
pub fn grazing_fade(axis_dir: Vec3, view_dir: Vec3) -> f32 {
    let a = axis_dir.try_normalize().unwrap_or(Vec3::X);
    let v = view_dir.try_normalize().unwrap_or(Vec3::Z);
    let perp = a.cross(v).length();
    let t = ((perp - 0.08) / (0.25 - 0.08)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Snap `value` to nearest multiple of `step` when `step > 0`.
#[must_use]
pub fn snap_scalar(value: f32, step: f32) -> f32 {
    if step > 1e-6 && value.is_finite() {
        (value / step).round() * step
    } else {
        value
    }
}

/// Hit-test a 3D transform gizmo under `cursor_px` using constant 96dp scaling.
#[must_use]
pub fn hit_test_transform_gizmo(
    pose: NodePose3D,
    tool: GizmoTool,
    space: TransformSpace,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    hit_test_transform_gizmo_with_rect(pose, tool, space, None, Vec2::ZERO, camera, cursor_px)
}

/// Hit-test a 3D transform gizmo under `cursor_px`, using optional explicit
/// world-space `(rect_size, rect_offset)` bounds for [`GizmoTool::Rect`].
#[must_use]
pub fn hit_test_transform_gizmo_with_rect(
    pose: NodePose3D,
    tool: GizmoTool,
    space: TransformSpace,
    rect_size: Option<Vec2>,
    rect_offset: Vec2,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    if tool == GizmoTool::Rect {
        return rect::hit_test_rect_3d(
            pose.position.to_glam(),
            pose.rotation.to_glam(),
            rect_size,
            rect_offset,
            camera,
            cursor_px,
        );
    }

    let origin = pose.position.to_glam();
    let scale = camera.dp_scale_at(origin, 96.0);
    let (ax, ay, az) = gizmo_basis(pose.rotation.to_glam(), space);
    let (sx, sy, sz) = octant_signs(origin, camera.position, ax, ay, az);
    let view_dir = (camera.position - origin).try_normalize().unwrap_or(-camera.forward);
    let threshold = camera.px(11.0);

    if let Some(center_px) = camera.world_to_screen(origin)
        && cursor_px.distance(center_px) <= threshold
        && matches!(tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal)
    {
        return TransformGizmoPart::Uniform;
    }

    if matches!(tool, GizmoTool::Move | GizmoTool::Universal) {
        let planes = [
            (TransformGizmoPart::PlaneXY, ax * sx, ay * sy),
            (TransformGizmoPart::PlaneXZ, ax * sx, az * sz),
            (TransformGizmoPart::PlaneYZ, ay * sy, az * sz),
        ];
        for (part, u, v) in planes {
            let p_center = origin + ((u + v) * (scale * 0.30));
            if let Some(sp) = camera.world_to_screen(p_center)
                && cursor_px.distance(sp) <= camera.px(13.0)
            {
                return part;
            }
        }
    }

    let mut best_part = TransformGizmoPart::None;
    let mut best_dist = threshold;

    if matches!(tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal) {
        let stem_scale = if tool == GizmoTool::Universal {
            scale * 1.15
        } else {
            scale
        };
        let axes = [
            (TransformGizmoPart::AxisX, TransformGizmoPart::ScaleX, ax),
            (TransformGizmoPart::AxisY, TransformGizmoPart::ScaleY, ay),
            (TransformGizmoPart::AxisZ, TransformGizmoPart::ScaleZ, az),
        ];
        if tool == GizmoTool::Universal {
            let box_threshold = camera.px(8.0);
            let mut best_box: Option<(TransformGizmoPart, f32)> = None;
            for (_, scale_part, dir) in axes {
                if grazing_fade(dir, view_dir) < 0.05 {
                    continue;
                }
                if let (Some(box_px), Some(tip_px)) = (
                    camera.world_to_screen(origin + dir * (stem_scale * 0.82)),
                    camera.world_to_screen(origin + dir * stem_scale),
                ) {
                    let dist = cursor_px.distance(box_px);
                    if dist <= box_threshold
                        && dist < cursor_px.distance(tip_px)
                        && best_box.is_none_or(|(_, best)| dist < best)
                    {
                        best_box = Some((scale_part, dist));
                    }
                }
            }
            if let Some((part, _)) = best_box {
                return part;
            }
        }
        if let Some(s0) = camera.world_to_screen(origin) {
            for (part, _, dir) in axes {
                if grazing_fade(dir, view_dir) < 0.05 {
                    continue;
                }
                if let Some(s1) = camera.world_to_screen(origin + dir * stem_scale) {
                    let dist = helpers::point_segment_distance(cursor_px, s0, s1);
                    if dist < best_dist {
                        best_dist = dist;
                        best_part = part;
                    }
                }
            }
        }
    }

    if matches!(tool, GizmoTool::Rotate | GizmoTool::Universal) {
        let ring_r = if tool == GizmoTool::Universal {
            scale * 0.78
        } else {
            scale * 0.92
        };
        let rings = if tool == GizmoTool::Universal {
            [
                (TransformGizmoPart::RotateX, ay, az),
                (TransformGizmoPart::RotateY, az, ax),
                (TransformGizmoPart::RotateZ, ax, ay),
            ]
        } else {
            [
                (TransformGizmoPart::AxisX, ay, az),
                (TransformGizmoPart::AxisY, az, ax),
                (TransformGizmoPart::AxisZ, ax, ay),
            ]
        };
        let segs = 40;
        for (part, u, v) in rings {
            let mut prev = None;
            for i in 0..=segs {
                let ang = core::f32::consts::TAU * (i as f32 / segs as f32);
                let dir = (u * ang.cos() + v * ang.sin()).normalize();
                if dir.dot(view_dir) < -0.15 {
                    prev = None;
                    continue;
                }
                let pt = origin + dir * ring_r;
                let cur = camera.world_to_screen(pt);
                if let (Some(a), Some(b)) = (prev, cur) {
                    let dist = helpers::point_segment_distance(cursor_px, a, b);
                    if dist < best_dist {
                        best_dist = dist;
                        best_part = part;
                    }
                }
                prev = cur;
            }
        }
        if let Some(c_px) = camera.world_to_screen(origin)
            && let Some(edge_px) = camera.world_to_screen(origin + camera.right * (scale * 1.08))
        {
            let outer_r_px = c_px.distance(edge_px);
            let dist = (cursor_px.distance(c_px) - outer_r_px).abs();
            if dist < best_dist {
                best_part = TransformGizmoPart::ScreenRotate;
            }
        }
    }

    best_part
}

/// Draw the GPU-backed 3D transform manipulator for `state`.
pub fn draw_transform_gizmo_3d(
    gizmos: &mut Gizmos3D,
    state: &TransformGizmoState,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
) {
    let origin = state.pose.position.to_glam();
    let scale = camera.dp_scale_at(origin, 96.0);
    let view_dir = (camera.position - origin).try_normalize().unwrap_or(-camera.forward);
    let (ax, ay, az) = gizmo_basis(state.pose.rotation.to_glam(), state.space);
    let (sx, sy, sz) = octant_signs(origin, camera.position, ax, ay, az);

    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);

    if state.drag_active {
        helpers::draw_drag_guides(&mut gizmos, state, camera, scale, (ax, ay, az), palette);
    }

    let part_color = |part: TransformGizmoPart, base: Color, locked: bool| -> Color {
        if locked {
            return palette.locked;
        }
        if state.active == part {
            palette.active
        } else if state.hovered == part {
            palette.hovered(base)
        } else {
            base
        }
    };

    if matches!(state.tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal) {
        let len = if state.tool == GizmoTool::Universal {
            scale * 1.15
        } else {
            scale
        };
        let axes = [
            (
                TransformGizmoPart::AxisX,
                TransformGizmoPart::ScaleX,
                ax,
                palette.axis_x,
                state.locked_axes[0],
            ),
            (
                TransformGizmoPart::AxisY,
                TransformGizmoPart::ScaleY,
                ay,
                palette.axis_y,
                state.locked_axes[1],
            ),
            (
                TransformGizmoPart::AxisZ,
                TransformGizmoPart::ScaleZ,
                az,
                palette.axis_z,
                state.locked_axes[2],
            ),
        ];
        for (part, scale_part, dir, base, locked) in axes {
            let fade = grazing_fade(dir, view_dir);
            if fade <= 0.02 {
                continue;
            }
            let mut color = part_color(part, base, locked);
            color = acacia_core::engine::color(color.r(), color.g(), color.b(), color.a() * fade);
            let width = camera.px(helpers::hot_width(state, part));
            let mut gizmos = gizmos.with_line_width(width);
            let start = origin + dir * (len * 0.14);
            let end = origin + dir * len;
            if state.tool == GizmoTool::Scale {
                gizmos.line(start.to_script(), end.to_script(), color);
                gizmos.box_filled(
                    NodePose3D::new(end.to_script(), state.pose.rotation, Vector3::ONE),
                    Vector3::splat(len * 0.10),
                    color,
                );
            } else {
                gizmos.arrow(start.to_script(), end.to_script(), len * 0.16, color);
                if state.tool == GizmoTool::Universal {
                    let mut box_color = part_color(scale_part, base, locked);
                    box_color =
                        acacia_core::engine::color(box_color.r(), box_color.g(), box_color.b(), box_color.a() * fade);
                    gizmos.box_filled(
                        NodePose3D::new(
                            (origin + dir * (len * 0.82)).to_script(),
                            state.pose.rotation,
                            Vector3::ONE,
                        ),
                        Vector3::splat(len * 0.07),
                        box_color,
                    );
                }
            }
        }
    }

    if matches!(state.tool, GizmoTool::Move | GizmoTool::Universal) {
        let planes = [
            (TransformGizmoPart::PlaneXY, ax * sx, ay * sy, palette.plane_xy),
            (TransformGizmoPart::PlaneXZ, ax * sx, az * sz, palette.plane_xz),
            (TransformGizmoPart::PlaneYZ, ay * sy, az * sz, palette.plane_yz),
        ];
        let p_min = scale * 0.22;
        let p_max = scale * 0.42;
        for (part, u, v, base) in planes {
            let c = part_color(part, base, false);
            let q = [
                origin + u * p_min + v * p_min,
                origin + u * p_max + v * p_min,
                origin + u * p_max + v * p_max,
                origin + u * p_min + v * p_max,
            ];
            let border = acacia_core::engine::color(c.r(), c.g(), c.b(), PLANE_OUTLINE_ALPHA);
            let mut gizmos = gizmos.with_line_width(camera.px(THIN_LINE_WIDTH_PX));
            gizmos.polyline(script_slice(&q), true, border);
        }
    }

    if matches!(state.tool, GizmoTool::Rotate | GizmoTool::Universal) {
        let ring_r = if state.tool == GizmoTool::Universal {
            scale * 0.78
        } else {
            scale * 0.92
        };
        let rings = if state.tool == GizmoTool::Universal {
            [
                (
                    TransformGizmoPart::RotateX,
                    ax,
                    ay,
                    palette.axis_x,
                    state.locked_axes[0],
                ),
                (
                    TransformGizmoPart::RotateY,
                    ay,
                    az,
                    palette.axis_y,
                    state.locked_axes[1],
                ),
                (
                    TransformGizmoPart::RotateZ,
                    az,
                    ax,
                    palette.axis_z,
                    state.locked_axes[2],
                ),
            ]
        } else {
            [
                (TransformGizmoPart::AxisX, ax, ay, palette.axis_x, state.locked_axes[0]),
                (TransformGizmoPart::AxisY, ay, az, palette.axis_y, state.locked_axes[1]),
                (TransformGizmoPart::AxisZ, az, ax, palette.axis_z, state.locked_axes[2]),
            ]
        };
        for (part, normal, ref_u, base, locked) in rings {
            let color = part_color(part, base, locked);
            let width = camera.px(helpers::hot_width(state, part));
            let mut gizmos = gizmos.with_line_width(width);
            helpers::draw_front_hemisphere_arc(&mut gizmos, origin, normal, ref_u, ring_r, view_dir, color);
            if state.drag_active && state.active == part && state.drag_delta_angle.abs() > 1e-4 {
                gizmos.sector(
                    origin.to_script(),
                    normal.to_script(),
                    ref_u.to_script(),
                    ring_r,
                    state.drag_delta_angle,
                    palette.delta_fill,
                );
            }
        }
        let outer_c = part_color(TransformGizmoPart::ScreenRotate, palette.screen_ring, false);
        let mut gizmos = gizmos.with_line_width(camera.px(THIN_LINE_WIDTH_PX));
        gizmos.circle(origin.to_script(), view_dir.to_script(), scale * 1.08, outer_c);
    }

    if matches!(state.tool, GizmoTool::Scale | GizmoTool::Universal) {
        let c = part_color(TransformGizmoPart::Uniform, palette.uniform_cube, false);
        gizmos.box_filled(
            NodePose3D::new(origin.to_script(), state.pose.rotation, Vector3::ONE),
            Vector3::splat(scale * 0.13),
            c,
        );
    }

    if state.tool == GizmoTool::Rect {
        rect::draw_rect_tool_3d(&mut gizmos, state, camera, palette);
    }
}

/// Draw the GPU-backed 2D transform manipulator for `state`.
pub fn draw_transform_gizmo_2d(
    gizmos: &mut Gizmos2D,
    state: &TransformGizmoState,
    size_2d: Vec2,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
) {
    let origin = state.pose.position.to_glam().truncate();
    let scale = camera.dp_scale_at(origin.extend(0.0), 84.0);
    let rot = match state.space {
        TransformSpace::Global => 0.0,
        TransformSpace::Local => state.pose.rotation.to_glam().to_euler(glam::EulerRot::ZYX).0,
    };
    let (s, c) = rot.sin_cos();
    let ax = Vec2::new(c, s);
    let ay = Vec2::new(-s, c);

    let mut gizmos = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
    let mut gizmos = gizmos.with_depth_mode(GizmoDepthMode::Overlay);

    let part_color = |part: TransformGizmoPart, base: Color| -> Color {
        if state.active == part {
            palette.active
        } else if state.hovered == part {
            palette.hovered(base)
        } else {
            base
        }
    };

    if matches!(state.tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal) {
        let x_c = part_color(TransformGizmoPart::AxisX, palette.axis_x);
        let y_c = part_color(TransformGizmoPart::AxisY, palette.axis_y);
        for (part, dir, color) in [
            (TransformGizmoPart::AxisX, ax, x_c),
            (TransformGizmoPart::AxisY, ay, y_c),
        ] {
            let mut gizmos = gizmos.with_line_width(camera.px(helpers::hot_width(state, part)));
            gizmos.arrow(
                (origin + dir * (scale * 0.14)).to_script(),
                (origin + dir * scale).to_script(),
                scale * 0.16,
                color,
            );
        }
    }
    if matches!(state.tool, GizmoTool::Move | GizmoTool::Universal) {
        let p_c = part_color(TransformGizmoPart::PlaneXY, palette.plane_xy);
        let center = origin + (ax + ay) * (scale * 0.28);
        gizmos.rect_filled(center.to_script(), Vector2::splat(scale * 0.22), rot, p_c);
    }
    if matches!(state.tool, GizmoTool::Rotate | GizmoTool::Universal) {
        let r = if state.tool == GizmoTool::Universal {
            scale * 0.72
        } else {
            scale * 0.90
        };
        let ring_part = if state.tool == GizmoTool::Universal {
            TransformGizmoPart::RotateZ
        } else {
            TransformGizmoPart::AxisZ
        };
        let z_c = part_color(ring_part, palette.axis_z);
        let mut gizmos = gizmos.with_line_width(camera.px(helpers::hot_width(state, ring_part)));
        gizmos.circle(origin.to_script(), r, z_c);
        if state.drag_active && state.drag_delta_angle.abs() > 1e-4 {
            gizmos.sector(origin.to_script(), r, 0.0, state.drag_delta_angle, palette.delta_fill);
        }
    }
    if state.tool == GizmoTool::Rect {
        rect::draw_rect_tool_2d(&mut gizmos, state, size_2d, camera, palette);
    }
}

/// Hit-test a 2D transform gizmo under `cursor_px`.
#[must_use]
pub fn hit_test_transform_gizmo_2d(
    pose: NodePose2D,
    tool: GizmoTool,
    space: TransformSpace,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    hit_test_transform_gizmo_2d_with_rect(pose, tool, space, None, Vec2::ZERO, camera, cursor_px)
}

/// Hit-test a 2D transform gizmo under `cursor_px`, using optional explicit
/// world-space `(rect_size, rect_offset)` bounds for [`GizmoTool::Rect`].
#[must_use]
pub fn hit_test_transform_gizmo_2d_with_rect(
    pose: NodePose2D,
    tool: GizmoTool,
    space: TransformSpace,
    rect_size: Option<Vec2>,
    rect_offset: Vec2,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    if tool == GizmoTool::Rect {
        return rect::hit_test_rect_2d(pose, rect_size, rect_offset, camera, cursor_px);
    }

    let origin = pose.position.to_glam().extend(0.0);
    let scale = camera.dp_scale_at(origin, 84.0);
    let rot = match space {
        TransformSpace::Global => 0.0,
        TransformSpace::Local => pose.rotation,
    };
    let (s, c) = rot.sin_cos();
    let ax = Vec3::new(c, s, 0.0);
    let ay = Vec3::new(-s, c, 0.0);

    if let Some(c_px) = camera.world_to_screen(origin)
        && cursor_px.distance(c_px) <= camera.px(10.0)
        && matches!(tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal)
    {
        return TransformGizmoPart::Uniform;
    }

    if matches!(tool, GizmoTool::Move | GizmoTool::Universal)
        && let Some(p_px) = camera.world_to_screen(origin + (ax + ay) * (scale * 0.28))
        && cursor_px.distance(p_px) <= camera.px(12.0)
    {
        return TransformGizmoPart::PlaneXY;
    }

    if matches!(tool, GizmoTool::Move | GizmoTool::Scale | GizmoTool::Universal)
        && let Some(s0) = camera.world_to_screen(origin)
    {
        if let Some(sx) = camera.world_to_screen(origin + ax * scale)
            && helpers::point_segment_distance(cursor_px, s0, sx) <= camera.px(10.0)
        {
            return TransformGizmoPart::AxisX;
        }
        if let Some(sy) = camera.world_to_screen(origin + ay * scale)
            && helpers::point_segment_distance(cursor_px, s0, sy) <= camera.px(10.0)
        {
            return TransformGizmoPart::AxisY;
        }
    }

    if matches!(tool, GizmoTool::Rotate | GizmoTool::Universal)
        && let Some(c_px) = camera.world_to_screen(origin)
    {
        let r = if tool == GizmoTool::Universal {
            scale * 0.72
        } else {
            scale * 0.90
        };
        if let Some(edge_px) = camera.world_to_screen(origin + ax * r) {
            let radius_px = c_px.distance(edge_px);
            if (cursor_px.distance(c_px) - radius_px).abs() <= camera.px(10.0) {
                return if tool == GizmoTool::Universal {
                    TransformGizmoPart::RotateZ
                } else {
                    TransformGizmoPart::AxisZ
                };
            }
        }
    }

    TransformGizmoPart::None
}

/// Normalize signed delta angle into `[-PI, PI]`.
#[must_use]
pub fn wrap_angle_pi(angle: f32) -> f32 {
    (angle + PI).rem_euclid(2.0 * PI) - PI
}
