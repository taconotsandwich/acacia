//! Interactive drag handles, ray-picking, and undoable property commits for 2D/3D zones.

use acacia_zone::{ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};
use glam::{Mat2, Quat, Vec2, Vec3};

const MIN_EXTENT: f32 = 0.01;

/// 3D ray for viewport handle picking and drag evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray3D {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray3D {
    pub fn new(origin: [f32; 3], direction: [f32; 3]) -> Option<Self> {
        let origin = Vec3::from_array(origin);
        let dir = Vec3::from_array(direction);
        let len_sq = dir.length_squared();
        if !origin.is_finite() || !dir.is_finite() || len_sq <= 1e-12 {
            return None;
        }
        Some(Self {
            origin,
            direction: dir / len_sq.sqrt(),
        })
    }

    pub fn intersect_plane(&self, plane_point: Vec3, plane_normal: Vec3) -> Option<Vec3> {
        let denom = self.direction.dot(plane_normal);
        if denom.abs() < 1e-5 {
            return None;
        }
        let t = (plane_point - self.origin).dot(plane_normal) / denom;
        (t >= 0.0).then(|| self.origin + self.direction * t)
    }

    pub fn closest_point_to_point(&self, target: Vec3) -> Vec3 {
        let t = (target - self.origin).dot(self.direction).max(0.0);
        self.origin + self.direction * t
    }

    pub fn closest_t_on_axis(&self, axis_origin: Vec3, axis_dir: Vec3) -> Option<f32> {
        let w = self.origin - axis_origin;
        let a = self.direction.dot(self.direction);
        let b = self.direction.dot(axis_dir);
        let c = axis_dir.dot(axis_dir);
        let d = self.direction.dot(w);
        let e = axis_dir.dot(w);
        let denom = a * c - b * b;
        if denom.abs() < 1e-6 {
            return None;
        }
        Some((a * e - b * d) / denom)
    }
}

/// What underlying zone property a handle modifies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoneHandleKind {
    RectSizeAxis { axis: usize, sign: f32 },
    BoxSizeAxis { axis: usize, sign: f32 },
    Radius,
    HalfHeight { sign: f32 },
    PolygonPoint(usize),
    HullPoint(usize),
    BlendDistance,
}

/// Interactive handle positioned in 2D world space.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneHandle2D {
    pub position: Vec2,
    pub axis: Vec2,
    pub kind: ZoneHandleKind,
    pub path: String,
    pub translation: Vec2,
    pub rotation: f32,
    pub scale: Vec2,
    pub shape: ZoneShape2D,
    pub blend_distance: f32,
}

/// Interactive handle positioned in 3D world space.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneHandle3D {
    pub position: Vec3,
    pub axis: Vec3,
    pub kind: ZoneHandleKind,
    pub path: String,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub shape: ZoneShape3D,
    pub blend_distance: f32,
}

/// Edited property value emitted on drag/release for live preview and single atomic commit.
#[derive(Clone, Debug, PartialEq)]
pub enum EditedZoneProperty {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
}

/// Result of dragging a 2D handle to a new pointer coordinate.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneDragResult2D {
    pub shape: ZoneShape2D,
    pub blend_distance: f32,
    pub path: String,
    pub value: EditedZoneProperty,
}

/// Result of dragging a 3D handle with a viewport ray.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneDragResult3D {
    pub shape: ZoneShape3D,
    pub blend_distance: f32,
    pub path: String,
    pub value: EditedZoneProperty,
}

/// Builds interactive 2D drag handles aligned with [`ZoneGeometry2D`].
pub fn build_handles_2d(
    shape: &ZoneShape2D,
    translation: Vec2,
    rotation: f32,
    scale: Vec2,
    blend_distance: f32,
) -> Vec<ZoneHandle2D> {
    if matches!(shape, ZoneShape2D::Global) {
        return Vec::new();
    }
    let Ok(geometry) = ZoneGeometry2D::prepare(shape, translation, rotation, scale) else {
        return Vec::new();
    };
    let placed = geometry.to_placed();
    let mat = Mat2::from_angle(rotation);
    let make = |position: Vec2, axis: Vec2, kind: ZoneHandleKind, path: String| ZoneHandle2D {
        position,
        axis: axis.normalize_or_zero(),
        kind,
        path,
        translation,
        rotation,
        scale,
        shape: shape.clone(),
        blend_distance: blend_distance.max(0.0),
    };

    let mut handles = Vec::new();
    let falloff = blend_distance.max(0.0);
    let mut blend_pos = None;
    match placed {
        acacia_zone::PlacedZone2D::Global => {}
        acacia_zone::PlacedZone2D::Rect { half_extents, .. } => {
            let hx = half_extents[0];
            let hy = half_extents[1];
            handles.push(make(
                translation + mat * Vec2::new(hx, 0.0),
                mat * Vec2::X,
                ZoneHandleKind::RectSizeAxis { axis: 0, sign: 1.0 },
                "Size".into(),
            ));
            handles.push(make(
                translation + mat * Vec2::new(-hx, 0.0),
                mat * -Vec2::X,
                ZoneHandleKind::RectSizeAxis { axis: 0, sign: -1.0 },
                "Size".into(),
            ));
            handles.push(make(
                translation + mat * Vec2::new(0.0, hy),
                mat * Vec2::Y,
                ZoneHandleKind::RectSizeAxis { axis: 1, sign: 1.0 },
                "Size".into(),
            ));
            handles.push(make(
                translation + mat * Vec2::new(0.0, -hy),
                mat * -Vec2::Y,
                ZoneHandleKind::RectSizeAxis { axis: 1, sign: -1.0 },
                "Size".into(),
            ));
            blend_pos = Some((translation + mat * Vec2::new(0.0, hy + falloff), mat * Vec2::Y));
        }
        acacia_zone::PlacedZone2D::Circle { radius, .. } => {
            handles.push(make(
                translation + mat * Vec2::new(radius, 0.0),
                mat * Vec2::X,
                ZoneHandleKind::Radius,
                "Radius".into(),
            ));
            blend_pos = Some((translation + mat * Vec2::new(0.0, radius + falloff), mat * Vec2::Y));
        }
        acacia_zone::PlacedZone2D::Capsule {
            radius, half_height, ..
        } => {
            handles.push(make(
                translation + mat * Vec2::new(radius, 0.0),
                mat * Vec2::X,
                ZoneHandleKind::Radius,
                "Radius".into(),
            ));
            handles.push(make(
                translation + mat * Vec2::new(0.0, half_height),
                mat * Vec2::Y,
                ZoneHandleKind::HalfHeight { sign: 1.0 },
                "HalfHeight".into(),
            ));
            blend_pos = Some((
                translation + mat * Vec2::new(radius + falloff, half_height * 0.5),
                mat * Vec2::X,
            ));
        }
        acacia_zone::PlacedZone2D::Polygon { .. } => {
            if let ZoneShape2D::Polygon { points } = shape {
                for (index, &pt) in points.iter().enumerate() {
                    let world = translation + mat * Vec2::new(pt.x * scale.x, pt.y * scale.y);
                    handles.push(make(
                        world,
                        Vec2::ZERO,
                        ZoneHandleKind::PolygonPoint(index),
                        format!("Points[{index}]"),
                    ));
                }
            }
            if let Some(bounds) = geometry.bounds() {
                let top = Vec2::new((bounds.min.x + bounds.max.x) * 0.5, bounds.max.y + falloff);
                blend_pos = Some((top, Vec2::Y));
            }
        }
    }

    if let Some((pos, axis)) = blend_pos {
        handles.push(make(pos, axis, ZoneHandleKind::BlendDistance, "BlendDistance".into()));
    }
    handles
}

/// Builds interactive 3D drag handles aligned with [`ZoneGeometry3D`].
pub fn build_handles_3d(
    shape: &ZoneShape3D,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    blend_distance: f32,
) -> Vec<ZoneHandle3D> {
    if matches!(shape, ZoneShape3D::Global) {
        return Vec::new();
    }
    let Ok(geometry) = ZoneGeometry3D::prepare(shape, translation, rotation, scale) else {
        return Vec::new();
    };
    let placed = geometry.to_placed();
    let make = |position: Vec3, axis: Vec3, kind: ZoneHandleKind, path: String| ZoneHandle3D {
        position,
        axis: axis.normalize_or_zero(),
        kind,
        path,
        translation,
        rotation,
        scale,
        shape: shape.clone(),
        blend_distance: blend_distance.max(0.0),
    };

    let mut handles = Vec::new();
    let falloff = blend_distance.max(0.0);
    let mut blend_pos = None;
    match placed {
        acacia_zone::PlacedZone3D::Global => {}
        acacia_zone::PlacedZone3D::Box { half_extents, .. } => {
            let axes = [Vec3::X, Vec3::Y, Vec3::Z];
            for (axis_idx, &local_axis) in axes.iter().enumerate() {
                for sign in [-1.0_f32, 1.0] {
                    let pos = translation + rotation * (local_axis * (half_extents[axis_idx] * sign));
                    let dir = rotation * (local_axis * sign);
                    handles.push(make(
                        pos,
                        dir,
                        ZoneHandleKind::BoxSizeAxis { axis: axis_idx, sign },
                        "Size".into(),
                    ));
                }
            }
            blend_pos = Some((
                translation + rotation * (Vec3::Y * (half_extents[1] + falloff)),
                rotation * Vec3::Y,
            ));
        }
        acacia_zone::PlacedZone3D::Sphere { radius, .. } => {
            for local_axis in [Vec3::X, Vec3::Z] {
                handles.push(make(
                    translation + rotation * (local_axis * radius),
                    rotation * local_axis,
                    ZoneHandleKind::Radius,
                    "Radius".into(),
                ));
            }
            blend_pos = Some((
                translation + rotation * (Vec3::Y * (radius + falloff)),
                rotation * Vec3::Y,
            ));
        }
        acacia_zone::PlacedZone3D::Capsule {
            radius, half_height, ..
        }
        | acacia_zone::PlacedZone3D::Cylinder {
            radius, half_height, ..
        } => {
            handles.push(make(
                translation + rotation * (Vec3::X * radius),
                rotation * Vec3::X,
                ZoneHandleKind::Radius,
                "Radius".into(),
            ));
            handles.push(make(
                translation + rotation * (Vec3::Y * half_height),
                rotation * Vec3::Y,
                ZoneHandleKind::HalfHeight { sign: 1.0 },
                "HalfHeight".into(),
            ));
            handles.push(make(
                translation - rotation * (Vec3::Y * half_height),
                rotation * -Vec3::Y,
                ZoneHandleKind::HalfHeight { sign: -1.0 },
                "HalfHeight".into(),
            ));
            blend_pos = Some((
                translation + rotation * (Vec3::Z * (radius + falloff)),
                rotation * Vec3::Z,
            ));
        }
        acacia_zone::PlacedZone3D::ConvexHull { .. } => {
            if let ZoneShape3D::ConvexHull { points } = shape {
                for (index, &pt) in points.iter().enumerate() {
                    let world = translation + rotation * (pt * scale);
                    handles.push(make(
                        world,
                        Vec3::ZERO,
                        ZoneHandleKind::HullPoint(index),
                        format!("Points[{index}]"),
                    ));
                }
            }
            if let Some(bounds) = geometry.bounds() {
                let top = Vec3::new(
                    (bounds.min.x + bounds.max.x) * 0.5,
                    bounds.max.y + falloff,
                    (bounds.min.z + bounds.max.z) * 0.5,
                );
                blend_pos = Some((top, Vec3::Y));
            }
        }
    }

    if let Some((pos, axis)) = blend_pos {
        handles.push(make(pos, axis, ZoneHandleKind::BlendDistance, "BlendDistance".into()));
    }
    handles
}

/// Picks the closest 2D handle within `max_distance` of `pointer`.
pub fn pick_handle_2d(handles: &[ZoneHandle2D], pointer: Vec2, max_distance: f32) -> Option<ZoneHandle2D> {
    handles
        .iter()
        .filter_map(|handle| {
            let d = handle.position.distance(pointer);
            (d <= max_distance).then_some((d, handle))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| h.clone())
}

/// Picks the closest 3D handle near `ray` (scaled to camera distance when `eye` is provided).
pub fn pick_handle_3d(handles: &[ZoneHandle3D], ray: &Ray3D, eye: Option<Vec3>) -> Option<ZoneHandle3D> {
    handles
        .iter()
        .filter_map(|handle| {
            let closest = ray.closest_point_to_point(handle.position);
            let dist = closest.distance(handle.position);
            let threshold = eye.map_or(0.25, |e| (e.distance(handle.position) * 0.04).max(0.15));
            (dist <= threshold).then_some((dist, handle))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| h.clone())
}

/// Evaluates a live drag on `handle` to a 2D pointer point, returning the
/// preview shape/falloff and exact property edit to commit on release.
pub fn drag_handle_2d(handle: &ZoneHandle2D, pointer: Vec2) -> Option<ZoneDragResult2D> {
    if !pointer.is_finite() {
        return None;
    }
    let inv_rot = Mat2::from_angle(-handle.rotation);
    let local_world = inv_rot * (pointer - handle.translation);
    let mut next_shape = handle.shape.clone();
    let mut next_blend = handle.blend_distance;

    let value = match handle.kind {
        ZoneHandleKind::RectSizeAxis { axis, sign } => {
            let ZoneShape2D::Rect { ref mut size } = next_shape else {
                return None;
            };
            let s = if axis == 0 {
                safe_abs(handle.scale.x)
            } else {
                safe_abs(handle.scale.y)
            };
            let world_half = (local_world[axis] * sign).max(MIN_EXTENT * 0.5);
            let local_full = ((world_half * 2.0) / s).max(MIN_EXTENT);
            size[axis] = local_full;
            EditedZoneProperty::Vec2(size.to_array())
        }
        ZoneHandleKind::Radius => match next_shape {
            ZoneShape2D::Circle { ref mut radius } => {
                let s = safe_abs(handle.scale.x).max(safe_abs(handle.scale.y));
                let world_r = local_world.length().max(MIN_EXTENT);
                *radius = (world_r / s).max(MIN_EXTENT);
                EditedZoneProperty::Float(*radius)
            }
            ZoneShape2D::Capsule { ref mut radius, .. } => {
                let s = safe_abs(handle.scale.x).max(safe_abs(handle.scale.y));
                let world_r = local_world.x.abs().max(MIN_EXTENT);
                *radius = (world_r / s).max(MIN_EXTENT);
                EditedZoneProperty::Float(*radius)
            }
            _ => return None,
        },
        ZoneHandleKind::HalfHeight { sign } => {
            let ZoneShape2D::Capsule {
                ref mut half_height, ..
            } = next_shape
            else {
                return None;
            };
            let s = safe_abs(handle.scale.y);
            let world_hh = (local_world.y * sign).max(0.0);
            *half_height = world_hh / s;
            EditedZoneProperty::Float(*half_height)
        }
        ZoneHandleKind::PolygonPoint(index) => {
            let ZoneShape2D::Polygon { ref mut points } = next_shape else {
                return None;
            };
            let pt = points.get_mut(index)?;
            let unscaled = Vec2::new(
                local_world.x / safe_signed(handle.scale.x),
                local_world.y / safe_signed(handle.scale.y),
            );
            *pt = unscaled;
            EditedZoneProperty::Vec2(unscaled.to_array())
        }
        ZoneHandleKind::BlendDistance => {
            let geom =
                ZoneGeometry2D::prepare(&handle.shape, handle.translation, handle.rotation, handle.scale).ok()?;
            let proj = geom.project(pointer);
            next_blend = if proj.inside { 0.0 } else { proj.distance.max(0.0) };
            EditedZoneProperty::Float(next_blend)
        }
        ZoneHandleKind::BoxSizeAxis { .. } | ZoneHandleKind::HullPoint(_) => return None,
    };

    Some(ZoneDragResult2D {
        shape: next_shape,
        blend_distance: next_blend,
        path: handle.path.clone(),
        value,
    })
}

/// Evaluates a live drag on `handle` using `ray`, returning the preview
/// shape/falloff and exact property edit to commit on release.
pub fn drag_handle_3d(handle: &ZoneHandle3D, ray: &Ray3D) -> Option<ZoneDragResult3D> {
    let mut next_shape = handle.shape.clone();
    let mut next_blend = handle.blend_distance;
    let inv_rot = handle.rotation.inverse();

    let value = match handle.kind {
        ZoneHandleKind::BoxSizeAxis { axis, sign } => {
            let ZoneShape3D::Box { ref mut size } = next_shape else {
                return None;
            };
            let world_axis = handle.axis;
            let t = ray.closest_t_on_axis(handle.translation, world_axis)?;
            let s = safe_abs(handle.scale[axis]);
            let local_signed = sign * (inv_rot * (world_axis * t))[axis];
            let world_half = local_signed.max(MIN_EXTENT * 0.5);
            let local_full = ((world_half * 2.0) / s).max(MIN_EXTENT);
            size[axis] = local_full;
            EditedZoneProperty::Vec3(size.to_array())
        }
        ZoneHandleKind::Radius => {
            let t = ray.closest_t_on_axis(handle.translation, handle.axis)?;
            let max_scale = match next_shape {
                ZoneShape3D::Sphere { .. } => safe_abs(handle.scale.x)
                    .max(safe_abs(handle.scale.y))
                    .max(safe_abs(handle.scale.z)),
                _ => safe_abs(handle.scale.x).max(safe_abs(handle.scale.z)),
            };
            let world_r = t.abs().max(MIN_EXTENT);
            let local_r = (world_r / max_scale).max(MIN_EXTENT);
            match next_shape {
                ZoneShape3D::Sphere { ref mut radius }
                | ZoneShape3D::Capsule { ref mut radius, .. }
                | ZoneShape3D::Cylinder { ref mut radius, .. } => {
                    *radius = local_r;
                }
                _ => return None,
            }
            EditedZoneProperty::Float(local_r)
        }
        ZoneHandleKind::HalfHeight { .. } => {
            let t = ray.closest_t_on_axis(handle.translation, handle.axis)?;
            let s = safe_abs(handle.scale.y);
            let world_hh = t.max(0.0);
            let local_hh = world_hh / s;
            match next_shape {
                ZoneShape3D::Capsule {
                    ref mut half_height, ..
                }
                | ZoneShape3D::Cylinder {
                    ref mut half_height, ..
                } => {
                    *half_height = local_hh;
                }
                _ => return None,
            }
            EditedZoneProperty::Float(local_hh)
        }
        ZoneHandleKind::HullPoint(index) => {
            let ZoneShape3D::ConvexHull { ref mut points } = next_shape else {
                return None;
            };
            let plane_normal = if ray.direction.abs_diff_eq(Vec3::ZERO, 1e-6) {
                Vec3::Y
            } else {
                -ray.direction
            };
            let hit = ray.intersect_plane(handle.position, plane_normal)?;
            let local = inv_rot * (hit - handle.translation);
            let unscaled = Vec3::new(
                local.x / safe_signed(handle.scale.x),
                local.y / safe_signed(handle.scale.y),
                local.z / safe_signed(handle.scale.z),
            );
            *points.get_mut(index)? = unscaled;
            EditedZoneProperty::Vec3(unscaled.to_array())
        }
        ZoneHandleKind::BlendDistance => {
            let world_pt = if handle.axis.length_squared() > 1e-6 {
                let t = ray.closest_t_on_axis(handle.translation, handle.axis).unwrap_or(0.0);
                handle.translation + handle.axis * t.max(0.0)
            } else {
                ray.closest_point_to_point(handle.position)
            };
            let geom =
                ZoneGeometry3D::prepare(&handle.shape, handle.translation, handle.rotation, handle.scale).ok()?;
            let proj = geom.project(world_pt);
            next_blend = if proj.inside { 0.0 } else { proj.distance.max(0.0) };
            EditedZoneProperty::Float(next_blend)
        }
        ZoneHandleKind::RectSizeAxis { .. } | ZoneHandleKind::PolygonPoint(_) => return None,
    };

    Some(ZoneDragResult3D {
        shape: next_shape,
        blend_distance: next_blend,
        path: handle.path.clone(),
        value,
    })
}

fn safe_abs(value: f32) -> f32 {
    value.abs().max(1e-4)
}

fn safe_signed(value: f32) -> f32 {
    if value.abs() < 1e-4 {
        if value < 0.0 { -1e-4 } else { 1e-4 }
    } else {
        value
    }
}
