//! Declarative drag handles and shape property evaluation for 2D/3D zones.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector2, Vector3};
use acacia_editor_protocol::viewport::{GizmoMarkerShape, ToolHandle};
use acacia_editor_theme::viewport::ZONE_HANDLE_SIZE_PX;
use acacia_zone::{ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};
use glam::{Mat2, Quat, Vec2, Vec3};

const MIN_EXTENT: f32 = 0.01;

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

impl ZoneHandleKind {
    fn undo_label(self) -> &'static str {
        match self {
            Self::RectSizeAxis { .. } | Self::BoxSizeAxis { .. } => "Resize Zone",
            Self::Radius => "Resize Zone Radius",
            Self::HalfHeight { .. } => "Resize Zone Height",
            Self::PolygonPoint(_) | Self::HullPoint(_) => "Move Zone Point",
            Self::BlendDistance => "Adjust Zone Falloff",
        }
    }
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

impl ZoneHandle2D {
    /// Build a declarative [`ToolHandle`] for this 2D zone handle.
    #[must_use]
    pub fn to_tool_handle(&self, id: u64) -> ToolHandle {
        ToolHandle::free_move_2d(id, self.position.to_array())
            .with_size_px(ZONE_HANDLE_SIZE_PX)
            .with_shape(GizmoMarkerShape::Square)
            .with_label(self.kind.undo_label())
    }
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

impl ZoneHandle3D {
    /// Build a declarative [`ToolHandle`] for this 3D zone handle.
    #[must_use]
    pub fn to_tool_handle(&self, id: u64) -> ToolHandle {
        let label = self.kind.undo_label();
        if self.axis.length_squared() > 1e-6 {
            ToolHandle::axis_slider(id, self.position.to_array(), self.axis.to_array()).with_label(label)
        } else {
            ToolHandle::free_move_3d(id, self.position.to_array())
                .with_size_px(ZONE_HANDLE_SIZE_PX)
                .with_shape(GizmoMarkerShape::Square)
                .with_label(label)
        }
    }
}

/// Edited property value emitted when a zone handle is dragged.
#[derive(Clone, Debug, PartialEq)]
pub enum EditedZoneProperty {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
}

/// Result of dragging a 2D handle to a world-space point.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneDragResult2D {
    pub shape: ZoneShape2D,
    pub blend_distance: f32,
    pub path: String,
    pub value: EditedZoneProperty,
}

/// Result of dragging a 3D handle to a world-space point.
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
            if let ZoneShape2D::Polygon { points, .. } = shape {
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
            if let ZoneShape3D::ConvexHull { points, .. } = shape {
                for (index, &pt) in points.iter().enumerate() {
                    let world = translation + rotation * (pt.to_glam() * scale);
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

/// Evaluates dragging `handle` to a 2D world coordinate, returning the updated
/// shape/falloff and property edit.
pub fn drag_handle_2d(handle: &ZoneHandle2D, world_point: Vec2) -> Option<ZoneDragResult2D> {
    if !world_point.is_finite() {
        return None;
    }
    let inv_rot = Mat2::from_angle(-handle.rotation);
    let local_world = inv_rot * (world_point - handle.translation);
    let mut next_shape = handle.shape.clone();
    let mut next_blend = handle.blend_distance;

    let value = match handle.kind {
        ZoneHandleKind::RectSizeAxis { axis, sign } => {
            let ZoneShape2D::Rect { ref mut size, .. } = next_shape else {
                return None;
            };
            let s = if axis == 0 {
                safe_abs(handle.scale.x)
            } else {
                safe_abs(handle.scale.y)
            };
            let world_half = (local_world[axis] * sign).max(MIN_EXTENT * 0.5);
            let local_full = ((world_half * 2.0) / s).max(MIN_EXTENT);
            let mut sides = size.to_array();
            sides[axis] = local_full;
            *size = Vector2::from_array(sides);
            EditedZoneProperty::Vec2(sides)
        }
        ZoneHandleKind::Radius => match next_shape {
            ZoneShape2D::Circle { ref mut radius, .. } => {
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
            let ZoneShape2D::Polygon { ref mut points, .. } = next_shape else {
                return None;
            };
            let pt = points.get_mut(index)?;
            let unscaled = Vec2::new(
                local_world.x / safe_signed(handle.scale.x),
                local_world.y / safe_signed(handle.scale.y),
            );
            *pt = unscaled.to_script();
            EditedZoneProperty::Vec2(unscaled.to_array())
        }
        ZoneHandleKind::BlendDistance => {
            let geom =
                ZoneGeometry2D::prepare(&handle.shape, handle.translation, handle.rotation, handle.scale).ok()?;
            let proj = geom.project(world_point);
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

/// Evaluates dragging `handle` to a 3D world coordinate, returning the updated
/// shape/falloff and property edit.
pub fn drag_handle_3d(handle: &ZoneHandle3D, world_point: Vec3) -> Option<ZoneDragResult3D> {
    if !world_point.is_finite() {
        return None;
    }
    let mut next_shape = handle.shape.clone();
    let mut next_blend = handle.blend_distance;
    let inv_rot = handle.rotation.inverse();
    let delta = world_point - handle.translation;

    let value = match handle.kind {
        ZoneHandleKind::BoxSizeAxis { axis, sign } => {
            let ZoneShape3D::Box { ref mut size, .. } = next_shape else {
                return None;
            };
            let local = inv_rot * delta;
            let s = safe_abs(handle.scale[axis]);
            let world_half = (local[axis] * sign).max(MIN_EXTENT * 0.5);
            let local_full = ((world_half * 2.0) / s).max(MIN_EXTENT);
            let mut sides = size.to_array();
            sides[axis] = local_full;
            *size = Vector3::from_array(sides);
            EditedZoneProperty::Vec3(sides)
        }
        ZoneHandleKind::Radius => {
            let t = delta.dot(handle.axis);
            let max_scale = match next_shape {
                ZoneShape3D::Sphere { .. } => safe_abs(handle.scale.x)
                    .max(safe_abs(handle.scale.y))
                    .max(safe_abs(handle.scale.z)),
                _ => safe_abs(handle.scale.x).max(safe_abs(handle.scale.z)),
            };
            let world_r = t.max(MIN_EXTENT);
            let local_r = (world_r / max_scale).max(MIN_EXTENT);
            match next_shape {
                ZoneShape3D::Sphere { ref mut radius, .. }
                | ZoneShape3D::Capsule { ref mut radius, .. }
                | ZoneShape3D::Cylinder { ref mut radius, .. } => {
                    *radius = local_r;
                }
                _ => return None,
            }
            EditedZoneProperty::Float(local_r)
        }
        ZoneHandleKind::HalfHeight { .. } => {
            let t = delta.dot(handle.axis);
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
            let ZoneShape3D::ConvexHull { ref mut points, .. } = next_shape else {
                return None;
            };
            let local = inv_rot * delta;
            let unscaled = Vec3::new(
                local.x / safe_signed(handle.scale.x),
                local.y / safe_signed(handle.scale.y),
                local.z / safe_signed(handle.scale.z),
            );
            *points.get_mut(index)? = unscaled.to_script();
            EditedZoneProperty::Vec3(unscaled.to_array())
        }
        ZoneHandleKind::BlendDistance => {
            let world_pt = if handle.axis.length_squared() > 1e-6 {
                let t = delta.dot(handle.axis).max(0.0);
                handle.translation + handle.axis * t
            } else {
                world_point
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
