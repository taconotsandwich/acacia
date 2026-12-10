//! The square handles the scene view draws on the selected light, and how a
//! pointer ray drags the light field each one edits. The package that draws
//! lights hands them out; the view grabs, drags and draws them, and the host
//! writes the final value through the property-edit path, so a drag undoes
//! in one step.

use acacia_core::Entity;
use acacia_ecs::World;
use glam::Vec3;

/// Below this, a ray is taken as parallel to a plane or an axis.
const PARALLEL_EPSILON: f32 = 1.0e-6;

/// How a pointer ray moves a handle's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightDrag {
    /// The distance from `center` to where the ray crosses the plane through
    /// `center` facing `normal`.
    Radius { center: Vec3, normal: Vec3 },
    /// How far along the unit `axis` from `origin` the point of the axis
    /// nearest the ray lies.
    Reach { origin: Vec3, axis: Vec3 },
    /// The angle from the unit `axis`, at `origin`, of where the ray crosses
    /// the plane through `origin` that holds `axis` and `side`.
    Angle { origin: Vec3, axis: Vec3, side: Vec3 },
}

impl LightDrag {
    /// The value the ray from `ray_origin` along the unit `ray_direction`
    /// gives, unclamped; `None` when the ray runs parallel to what it is
    /// measured against or meets it behind its origin.
    pub fn value(&self, ray_origin: Vec3, ray_direction: Vec3) -> Option<f32> {
        match *self {
            Self::Radius { center, normal } => {
                Some(ray_plane(ray_origin, ray_direction, center, normal)?.distance(center))
            }
            Self::Reach { origin, axis } => nearest_along(origin, axis, ray_origin, ray_direction),
            Self::Angle { origin, axis, side } => {
                let offset = ray_plane(ray_origin, ray_direction, origin, axis.cross(side))? - origin;
                let along = offset.dot(axis);
                Some((offset - axis * along).length().atan2(along))
            }
        }
    }
}

/// A square handle on a light: the component field it drags, where it sits
/// and the field's value there.
#[derive(Clone, Copy, Debug)]
pub struct LightHandle {
    /// The name of the component the field belongs to, as a node stores it.
    pub component: &'static str,
    /// The field's name in its component.
    pub field: &'static str,
    /// The field's value as the handle shows it.
    pub value: f32,
    /// The bounds a drag keeps the value in.
    pub min: f32,
    pub max: f32,
    /// Where the handle sits, in world space.
    pub at: Vec3,
    pub drag: LightDrag,
    /// Write a value of the field into the light of an entity in the shown
    /// world, so the view previews a drag before the host writes it.
    pub write: fn(&mut World, Entity, f32),
}

impl LightHandle {
    /// The value a drag of this handle along the ray gives, inside its
    /// bounds; `None` when the ray gives none.
    pub fn value_along(&self, ray_origin: Vec3, ray_direction: Vec3) -> Option<f32> {
        let value = self.drag.value(ray_origin, ray_direction)?;
        value.is_finite().then(|| value.clamp(self.min, self.max))
    }
}

/// A light field at the value a handle drag gives it, on the node it belongs
/// to.
#[derive(Clone, Debug, PartialEq)]
pub struct LightEdit {
    pub node: String,
    /// The name of the component the field belongs to, as a node stores it.
    pub component: &'static str,
    pub field: &'static str,
    pub value: f32,
}

/// Where the ray from `origin` along `direction` crosses the plane through
/// `point` facing `normal`, ahead of `origin`.
fn ray_plane(origin: Vec3, direction: Vec3, point: Vec3, normal: Vec3) -> Option<Vec3> {
    let facing = normal.dot(direction);
    if facing.abs() < PARALLEL_EPSILON {
        return None;
    }
    let t = (point - origin).dot(normal) / facing;
    (t >= 0.0).then(|| origin + direction * t)
}

/// How far along the unit `axis` from `origin` the point nearest the ray from
/// `ray_origin` along the unit `ray_direction` lies.
fn nearest_along(origin: Vec3, axis: Vec3, ray_origin: Vec3, ray_direction: Vec3) -> Option<f32> {
    let cosine = axis.dot(ray_direction);
    let across = 1.0 - cosine * cosine;
    if across < PARALLEL_EPSILON {
        return None;
    }
    let offset = origin - ray_origin;
    Some((cosine * offset.dot(ray_direction) - offset.dot(axis)) / across)
}

#[cfg(test)]
#[path = "../tests/world_view_light_handles.rs"]
mod tests;
