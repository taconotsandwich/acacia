use glam::{Mat4, Quat, Vec2, Vec3};

use crate::tool::{ToolDrawContext, ToolPointerButton, ToolPointerEvent, ToolPointerPhase};

/// Lifecycle phase of an interactive editor handle manipulation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HandleChange {
    #[default]
    None,
    Started,
    Changed,
    Ended,
}

/// Interaction state returned by [`EditorHandles`] widget methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HandleInteraction {
    pub active: bool,
    pub hot: bool,
    pub change: HandleChange,
}

impl HandleInteraction {
    #[must_use]
    pub const fn changed(self) -> bool {
        matches!(self.change, HandleChange::Changed)
    }
}

/// Immediate-mode interactive viewport handle controller for custom [`crate::EditorTool`] implementations.
///
/// Pass `pointer` inside `on_pointer` and `draw` inside `on_draw` (or both together when available).
#[derive(Clone, Debug, Default)]
pub struct EditorHandles {
    hot_id: Option<u64>,
    hot_part: u8,
    active_id: Option<u64>,
    active_part: u8,
    drag_origin: Vec3,
    drag_axis: Vec3,
    drag_start_point: Vec3,
    drag_start_angle: f32,
    drag_start_scalar: f32,
    drag_start_vec: Vec3,
    drag_start_rot: Quat,
    drag_scale_ref: f32,
}

impl EditorHandles {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn position_handle(
        &mut self,
        id: u64,
        position: &mut [f32; 3],
        rotation: [f32; 4],
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> HandleInteraction {
        let rot = normalize_quat(rotation);
        let axes = [rot * Vec3::X, rot * Vec3::Y, rot * Vec3::Z];
        let mut change = HandleChange::None;

        if let Some(ev) = pointer {
            let origin = Vec3::from_array(*position);
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let scale = dp_scale(vp, vs, origin, 84.0);
            let ray_o = Vec3::from_array(ev.ray_origin);
            let ray_d = Vec3::from_array(ev.ray_direction);

            match ev.phase {
                ToolPointerPhase::Move => {
                    let hit = hit_axes(ev.position, vp, vs, origin, &axes, scale, 10.0);
                    if hit != 0 {
                        self.hot_id = Some(id);
                        self.hot_part = hit;
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                        self.hot_part = 0;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary => {
                    let hit = hit_axes(ev.position, vp, vs, origin, &axes, scale, 10.0);
                    if hit != 0 {
                        let axis = axes[(hit - 1) as usize];
                        self.active_id = Some(id);
                        self.active_part = hit;
                        self.hot_id = Some(id);
                        self.hot_part = hit;
                        self.drag_origin = origin;
                        self.drag_axis = axis;
                        self.drag_start_point = project_ray_onto_axis(ray_o, ray_d, origin, axis);
                        self.drag_start_vec = origin;
                        change = HandleChange::Started;
                    }
                }
                ToolPointerPhase::Drag if self.active_id == Some(id) => {
                    let cur = project_ray_onto_axis(ray_o, ray_d, self.drag_origin, self.drag_axis);
                    let moved = (cur - self.drag_start_point).dot(self.drag_axis);
                    *position = (self.drag_start_vec + self.drag_axis * moved).to_array();
                    change = HandleChange::Changed;
                }
                ToolPointerPhase::Up if self.active_id == Some(id) => {
                    self.active_id = None;
                    self.active_part = 0;
                    change = HandleChange::Ended;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let origin = Vec3::from_array(*position);
            let scale = draw_scale(ctx, origin, 84.0);
            for (index, axis) in axes.iter().enumerate() {
                let part = (index + 1) as u8;
                let active = self.active_id == Some(id) && self.active_part == part;
                let hot = self.hot_id == Some(id) && self.hot_part == part;
                let color = part_color(active, hot, [AXIS_COLORS[index], AXIS_HOVER_COLORS[index]]);
                let _ = ctx.line(origin.to_array(), (origin + *axis * scale).to_array(), color, true);
                let _ = ctx.screen_disc((origin + *axis * scale).to_array(), 6.0, color);
            }
        }

        HandleInteraction {
            active: self.active_id == Some(id),
            hot: self.hot_id == Some(id),
            change,
        }
    }

    pub fn rotation_handle(
        &mut self,
        id: u64,
        position: [f32; 3],
        rotation: &mut [f32; 4],
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> HandleInteraction {
        let rot = normalize_quat(*rotation);
        let axes = [rot * Vec3::X, rot * Vec3::Y, rot * Vec3::Z];
        let origin = Vec3::from_array(position);
        let mut change = HandleChange::None;

        if let Some(ev) = pointer {
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let radius = dp_scale(vp, vs, origin, 78.0);
            let ray_o = Vec3::from_array(ev.ray_origin);
            let ray_d = Vec3::from_array(ev.ray_direction);

            match ev.phase {
                ToolPointerPhase::Move => {
                    let hit = hit_rings(ev.position, vp, vs, origin, &axes, radius, 10.0);
                    if hit != 0 {
                        self.hot_id = Some(id);
                        self.hot_part = hit;
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                        self.hot_part = 0;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary => {
                    let hit = hit_rings(ev.position, vp, vs, origin, &axes, radius, 10.0);
                    if hit != 0 {
                        let axis = axes[(hit - 1) as usize];
                        if let Some(pt) = project_ray_onto_plane(ray_o, ray_d, origin, axis) {
                            self.active_id = Some(id);
                            self.active_part = hit;
                            self.hot_id = Some(id);
                            self.hot_part = hit;
                            self.drag_origin = origin;
                            self.drag_axis = axis;
                            self.drag_start_angle = angle_in_plane(pt - origin, axis);
                            self.drag_start_rot = rot;
                            change = HandleChange::Started;
                        }
                    }
                }
                ToolPointerPhase::Drag if self.active_id == Some(id) => {
                    if let Some(pt) = project_ray_onto_plane(ray_o, ray_d, self.drag_origin, self.drag_axis) {
                        let angle = angle_in_plane(pt - self.drag_origin, self.drag_axis);
                        let delta = wrap_angle_pi(angle - self.drag_start_angle);
                        *rotation = (Quat::from_axis_angle(self.drag_axis, delta) * self.drag_start_rot)
                            .normalize()
                            .to_array();
                        change = HandleChange::Changed;
                    }
                }
                ToolPointerPhase::Up if self.active_id == Some(id) => {
                    self.active_id = None;
                    self.active_part = 0;
                    change = HandleChange::Ended;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let radius = draw_scale(ctx, origin, 78.0);
            for (index, axis) in axes.iter().enumerate() {
                let part = (index + 1) as u8;
                let active = self.active_id == Some(id) && self.active_part == part;
                let hot = self.hot_id == Some(id) && self.hot_part == part;
                let color = part_color(active, hot, [AXIS_COLORS[index], AXIS_HOVER_COLORS[index]]);
                let _ = ctx.wire_disc(position, axis.to_array(), radius, color, true);
            }
        }

        HandleInteraction {
            active: self.active_id == Some(id),
            hot: self.hot_id == Some(id),
            change,
        }
    }

    pub fn scale_handle(
        &mut self,
        id: u64,
        position: [f32; 3],
        rotation: [f32; 4],
        scale_val: &mut [f32; 3],
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> HandleInteraction {
        let rot = normalize_quat(rotation);
        let axes = [rot * Vec3::X, rot * Vec3::Y, rot * Vec3::Z];
        let origin = Vec3::from_array(position);
        let mut change = HandleChange::None;

        if let Some(ev) = pointer {
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let gizmo_len = dp_scale(vp, vs, origin, 84.0);
            let ray_o = Vec3::from_array(ev.ray_origin);
            let ray_d = Vec3::from_array(ev.ray_direction);

            match ev.phase {
                ToolPointerPhase::Move => {
                    let hit = hit_axes(ev.position, vp, vs, origin, &axes, gizmo_len, 10.0);
                    if hit != 0 {
                        self.hot_id = Some(id);
                        self.hot_part = hit;
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                        self.hot_part = 0;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary => {
                    let hit = hit_axes(ev.position, vp, vs, origin, &axes, gizmo_len, 10.0);
                    if hit != 0 {
                        let axis = axes[(hit - 1) as usize];
                        self.active_id = Some(id);
                        self.active_part = hit;
                        self.hot_id = Some(id);
                        self.hot_part = hit;
                        self.drag_origin = origin;
                        self.drag_axis = axis;
                        self.drag_start_point = project_ray_onto_axis(ray_o, ray_d, origin, axis);
                        self.drag_start_vec = Vec3::from_array(*scale_val);
                        self.drag_scale_ref = gizmo_len.max(1e-3);
                        change = HandleChange::Started;
                    }
                }
                ToolPointerPhase::Drag if self.active_id == Some(id) => {
                    let cur = project_ray_onto_axis(ray_o, ray_d, self.drag_origin, self.drag_axis);
                    let moved = (cur - self.drag_start_point).dot(self.drag_axis);
                    let factor = (1.0 + moved / self.drag_scale_ref).max(0.01);
                    let mut next = self.drag_start_vec;
                    match self.active_part {
                        1 => next.x *= factor,
                        2 => next.y *= factor,
                        3 => next.z *= factor,
                        _ => {}
                    }
                    *scale_val = next.to_array();
                    change = HandleChange::Changed;
                }
                ToolPointerPhase::Up if self.active_id == Some(id) => {
                    self.active_id = None;
                    self.active_part = 0;
                    change = HandleChange::Ended;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let gizmo_len = draw_scale(ctx, origin, 84.0);
            for (index, axis) in axes.iter().enumerate() {
                let part = (index + 1) as u8;
                let active = self.active_id == Some(id) && self.active_part == part;
                let hot = self.hot_id == Some(id) && self.hot_part == part;
                let color = part_color(active, hot, [AXIS_COLORS[index], AXIS_HOVER_COLORS[index]]);
                let tip = (origin + *axis * gizmo_len).to_array();
                let _ = ctx.line(position, tip, color, true);
                let _ = ctx.screen_square(tip, 7.0, color);
            }
        }

        HandleInteraction {
            active: self.active_id == Some(id),
            hot: self.hot_id == Some(id),
            change,
        }
    }

    pub fn slider(
        &mut self,
        id: u64,
        position: &mut [f32; 3],
        direction: [f32; 3],
        size_px: f32,
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> HandleInteraction {
        let dir = Vec3::from_array(direction).try_normalize().unwrap_or(Vec3::Y);
        let mut change = HandleChange::None;

        if let Some(ev) = pointer {
            let pos = Vec3::from_array(*position);
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let ray_o = Vec3::from_array(ev.ray_origin);
            let ray_d = Vec3::from_array(ev.ray_direction);
            let hit = hit_point(ev.position, vp, vs, pos, size_px.max(10.0));

            match ev.phase {
                ToolPointerPhase::Move => {
                    if hit {
                        self.hot_id = Some(id);
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary && hit => {
                    self.active_id = Some(id);
                    self.hot_id = Some(id);
                    self.drag_origin = pos;
                    self.drag_axis = dir;
                    self.drag_start_point = project_ray_onto_axis(ray_o, ray_d, pos, dir);
                    self.drag_start_vec = pos;
                    change = HandleChange::Started;
                }
                ToolPointerPhase::Drag if self.active_id == Some(id) => {
                    let cur = project_ray_onto_axis(ray_o, ray_d, self.drag_origin, self.drag_axis);
                    let moved = (cur - self.drag_start_point).dot(self.drag_axis);
                    *position = (self.drag_start_vec + self.drag_axis * moved).to_array();
                    change = HandleChange::Changed;
                }
                ToolPointerPhase::Up if self.active_id == Some(id) => {
                    self.active_id = None;
                    change = HandleChange::Ended;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let color = part_color(
                self.active_id == Some(id),
                self.hot_id == Some(id),
                [ACCENT_COLOR, ACCENT_HOVER_COLOR],
            );
            let _ = ctx.screen_disc(*position, size_px.max(6.0), color);
        }

        HandleInteraction {
            active: self.active_id == Some(id),
            hot: self.hot_id == Some(id),
            change,
        }
    }

    pub fn radius_handle(
        &mut self,
        id: u64,
        center: [f32; 3],
        normal: [f32; 3],
        radius: &mut f32,
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> HandleInteraction {
        let c = Vec3::from_array(center);
        let n = Vec3::from_array(normal).try_normalize().unwrap_or(Vec3::Y);
        let (u, v) = n.any_orthonormal_pair();
        let handles = [c + u * *radius, c - u * *radius, c + v * *radius, c - v * *radius];
        let mut change = HandleChange::None;

        if let Some(ev) = pointer {
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let ray_o = Vec3::from_array(ev.ray_origin);
            let ray_d = Vec3::from_array(ev.ray_direction);
            let hit = handles.iter().any(|p| hit_point(ev.position, vp, vs, *p, 10.0));

            match ev.phase {
                ToolPointerPhase::Move => {
                    if hit {
                        self.hot_id = Some(id);
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary && hit => {
                    if let Some(pt) = project_ray_onto_plane(ray_o, ray_d, c, n) {
                        self.active_id = Some(id);
                        self.hot_id = Some(id);
                        self.drag_origin = c;
                        self.drag_axis = n;
                        self.drag_start_scalar = *radius;
                        self.drag_start_point = pt;
                        change = HandleChange::Started;
                    }
                }
                ToolPointerPhase::Drag if self.active_id == Some(id) => {
                    if let Some(pt) = project_ray_onto_plane(ray_o, ray_d, self.drag_origin, self.drag_axis) {
                        *radius = pt.distance(self.drag_origin).max(0.01);
                        change = HandleChange::Changed;
                    }
                }
                ToolPointerPhase::Up if self.active_id == Some(id) => {
                    self.active_id = None;
                    change = HandleChange::Ended;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let color = part_color(
                self.active_id == Some(id),
                self.hot_id == Some(id),
                [ACCENT_COLOR, ACCENT_HOVER_COLOR],
            );
            let _ = ctx.wire_disc(center, n.to_array(), *radius, color, true);
            for grip in handles {
                let _ = ctx.screen_square(grip.to_array(), 6.0, color);
            }
        }

        HandleInteraction {
            active: self.active_id == Some(id),
            hot: self.hot_id == Some(id),
            change,
        }
    }

    pub fn button(
        &mut self,
        id: u64,
        position: [f32; 3],
        size_px: f32,
        pointer: Option<&ToolPointerEvent>,
        draw: Option<&mut ToolDrawContext>,
    ) -> bool {
        let mut clicked = false;
        if let Some(ev) = pointer {
            let vp = Mat4::from_cols_array(&ev.view_projection);
            let vs = Vec2::from_array(ev.view_size);
            let hit = hit_point(ev.position, vp, vs, Vec3::from_array(position), size_px.max(8.0));
            match ev.phase {
                ToolPointerPhase::Move => {
                    if hit {
                        self.hot_id = Some(id);
                    } else if self.hot_id == Some(id) {
                        self.hot_id = None;
                    }
                }
                ToolPointerPhase::Down if ev.button == ToolPointerButton::Primary && hit => {
                    self.hot_id = Some(id);
                    clicked = true;
                }
                _ => {}
            }
        }

        if let Some(ctx) = draw {
            let color = part_color(false, self.hot_id == Some(id), [ACCENT_COLOR, ACCENT_HOVER_COLOR]);
            let _ = ctx.screen_square(position, size_px.max(4.0), color);
        }

        clicked
    }
}

/// An opaque sRGB color from byte channels.
const fn srgb(red: u8, green: u8, blue: u8) -> [f32; 4] {
    [red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0, 1.0]
}

/// The editor theme's axis colors, and each moved 35% of the way toward
/// white in oklab, which a hovered axis takes.
pub(crate) const AXIS_COLORS: [[f32; 4]; 3] = [srgb(0xff, 0x6b, 0x6b), srgb(0x7b, 0xd8, 0x8f), srgb(0x6c, 0xb6, 0xff)];
pub(crate) const AXIS_HOVER_COLORS: [[f32; 4]; 3] =
    [srgb(0xff, 0xa3, 0x9e), srgb(0xac, 0xe6, 0xb6), srgb(0xa1, 0xd0, 0xff)];
/// The theme's accent, and the accent moved 35% of the way toward white in
/// oklab.
pub(crate) const ACCENT_COLOR: [f32; 4] = srgb(0x6e, 0x94, 0xcc);
pub(crate) const ACCENT_HOVER_COLOR: [f32; 4] = srgb(0x9f, 0xb9, 0xdf);
/// The theme's text color, which a dragged part takes.
pub(crate) const ACTIVE_COLOR: [f32; 4] = srgb(0xec, 0xec, 0xf2);

/// A part's color: `ACTIVE_COLOR` while dragged, `hover` under the pointer,
/// otherwise `base`.
fn part_color(active: bool, hot: bool, [base, hover]: [[f32; 4]; 2]) -> [f32; 4] {
    if active {
        ACTIVE_COLOR
    } else if hot {
        hover
    } else {
        base
    }
}

fn normalize_quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.is_finite() && q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn draw_scale(ctx: &ToolDrawContext, at: Vec3, target_px: f32) -> f32 {
    let world_per_px = ctx.pixels_to_world(at.to_array()).unwrap_or(0.0);
    if world_per_px > 1e-6 {
        world_per_px * target_px
    } else {
        target_px * 0.015
    }
}

fn dp_scale(view_proj: Mat4, view_size: Vec2, at: Vec3, target_px: f32) -> f32 {
    let clip = view_proj * at.extend(1.0);
    if clip.w <= 1e-5 || view_size.x <= 0.0 {
        return target_px * 0.015;
    }
    let ndc = clip.truncate() / clip.w;
    let beside = ndc + Vec3::new(2.0 / view_size.x, 0.0, 0.0);
    let world_per_px = view_proj.inverse().project_point3(beside).distance(at);
    if world_per_px.is_finite() && world_per_px > 1e-6 {
        world_per_px * target_px
    } else {
        target_px * 0.015
    }
}

fn world_to_screen(view_proj: Mat4, view_size: Vec2, world: Vec3) -> Option<Vec2> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 1e-5 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(Vec2::new(
        (ndc.x + 1.0) * 0.5 * view_size.x,
        (1.0 - ndc.y) * 0.5 * view_size.y,
    ))
}

fn hit_point(cursor: [f32; 2], vp: Mat4, vs: Vec2, world: Vec3, threshold_px: f32) -> bool {
    world_to_screen(vp, vs, world).is_some_and(|p| p.distance(Vec2::from_array(cursor)) <= threshold_px)
}

fn hit_axes(cursor: [f32; 2], vp: Mat4, vs: Vec2, origin: Vec3, axes: &[Vec3; 3], scale: f32, threshold: f32) -> u8 {
    let Some(s0) = world_to_screen(vp, vs, origin) else {
        return 0;
    };
    let cursor = Vec2::from_array(cursor);
    let mut best = (0_u8, threshold);
    for (idx, axis) in axes.iter().enumerate() {
        let Some(s1) = world_to_screen(vp, vs, origin + *axis * scale) else {
            continue;
        };
        let d = point_segment_dist(cursor, s0, s1);
        if d < best.1 {
            best = ((idx + 1) as u8, d);
        }
    }
    best.0
}

fn hit_rings(cursor: [f32; 2], vp: Mat4, vs: Vec2, origin: Vec3, axes: &[Vec3; 3], radius: f32, threshold: f32) -> u8 {
    let cursor = Vec2::from_array(cursor);
    let mut best = (0_u8, threshold);
    let segs = 32;
    for (idx, normal) in axes.iter().enumerate() {
        let (u, v) = normal.any_orthonormal_pair();
        let mut prev = world_to_screen(vp, vs, origin + u * radius);
        for i in 1..=segs {
            let ang = core::f32::consts::TAU * (i as f32 / segs as f32);
            let cur = world_to_screen(vp, vs, origin + (u * ang.cos() + v * ang.sin()) * radius);
            if let (Some(a), Some(b)) = (prev, cur) {
                let d = point_segment_dist(cursor, a, b);
                if d < best.1 {
                    best = ((idx + 1) as u8, d);
                }
            }
            prev = cur;
        }
    }
    best.0
}

fn point_segment_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn project_ray_onto_axis(ray_o: Vec3, ray_d: Vec3, origin: Vec3, axis: Vec3) -> Vec3 {
    let w0 = ray_o - origin;
    let a = ray_d.dot(ray_d);
    let b = ray_d.dot(axis);
    let c = axis.dot(axis);
    let d = ray_d.dot(w0);
    let e = axis.dot(w0);
    let denom = a * c - b * b;
    if denom.abs() < 1e-8 {
        return origin + axis * (e / c.max(1e-6));
    }
    let s = (a * e - b * d) / denom;
    origin + axis * s
}

fn project_ray_onto_plane(ray_o: Vec3, ray_d: Vec3, origin: Vec3, normal: Vec3) -> Option<Vec3> {
    let n = normal.try_normalize()?;
    let denom = ray_d.dot(n);
    if denom.abs() < 1e-5 {
        return None;
    }
    let t = (origin - ray_o).dot(n) / denom;
    Some(ray_o + ray_d * t)
}

fn angle_in_plane(v: Vec3, axis: Vec3) -> f32 {
    let (u, w) = axis.any_orthonormal_pair();
    v.dot(w).atan2(v.dot(u))
}

fn wrap_angle_pi(angle: f32) -> f32 {
    let pi = core::f32::consts::PI;
    (angle + pi).rem_euclid(2.0 * pi) - pi
}
