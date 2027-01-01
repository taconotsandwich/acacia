use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use core::convert::Infallible;

use acacia_ffi_abi::{ArgError, In, Out, copy_exact, out_slice, required, slice};
use acacia_physics2d::{Collider2D, ColliderShape2D, engine};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::{
    invalid_arg, require_finite_vec2, require_non_negative, require_positive, require_positive_vec2,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use super::{COLLIDER_OVERLAY_KEY, MISSING_COLLIDER};
use crate::ffi_types::{FfiColliderShape2D, FfiColliderShapeKind2D};

/// Fewest vertices a polygon shape needs: one triangle.
const POLYGON_MIN_VERTICES: usize = 3;

/// A collider shape as a script passes it: the scalar fields and the
/// borrowed buffer of polygon vertices or edge points.
pub(crate) struct ShapeArgs<'a> {
    shape: &'a FfiColliderShape2D,
    points: &'a [Vec2],
}

impl<'a> ShapeArgs<'a> {
    /// Borrow the shape arguments of an export.
    ///
    /// # Safety
    ///
    /// `points` comes with its count as [`slice`] requires.
    pub(crate) unsafe fn read(
        shape: In<'a, FfiColliderShape2D>,
        points: *const Vec2,
        point_count: i32,
    ) -> Result<Self, StatusCode> {
        let shape = required(shape).map_err(|err| report("shape", err))?;
        // SAFETY: the caller passes `points` with `point_count` values.
        let points = unsafe { slice(points, point_count) }.map_err(|err| report("points", err))?;
        Ok(Self { shape, points })
    }

    /// The collider shape these arguments describe, validated.
    pub(crate) fn to_shape(&self) -> Result<ColliderShape2D, StatusCode> {
        let shape = self.shape;
        match shape.kind {
            FfiColliderShapeKind2D::CIRCLE => Ok(ColliderShape2D::Circle {
                radius: require_positive(shape.radius, "circle radius")?,
            }),
            FfiColliderShapeKind2D::BOX => Ok(ColliderShape2D::Box {
                half_extents: require_positive_vec2(shape.half_extents.to_glam(), "box half extents")?,
            }),
            FfiColliderShapeKind2D::CAPSULE => Ok(ColliderShape2D::Capsule {
                half_height: require_non_negative(shape.half_height, "capsule half height")?,
                radius: require_positive(shape.radius, "capsule radius")?,
            }),
            FfiColliderShapeKind2D::POLYGON => Ok(ColliderShape2D::Polygon {
                vertices: polygon_vertices(self.points)?,
            }),
            FfiColliderShapeKind2D::EDGE => Ok(ColliderShape2D::Edge {
                points: edge_points(self.points)?,
            }),
            _ => invalid_arg("collider shape kind is not a ColliderShapeKind2D"),
        }
    }
}

/// The vertices of a simple polygon outline. Self-intersecting or degenerate
/// outlines pass: the backend skips them with a warning.
fn polygon_vertices(points: &[Vec2]) -> Result<Vec<Vec2>, StatusCode> {
    if points.len() < POLYGON_MIN_VERTICES {
        return invalid_arg("polygon collider needs at least three vertices");
    }
    for point in points {
        require_finite_vec2(*point, "polygon vertices")?;
    }
    Ok(points.to_vec())
}

fn edge_points(points: &[Vec2]) -> Result<Vec<Vec2>, StatusCode> {
    if !engine::is_valid_edge(points) {
        return invalid_arg("edge collider needs at least two finite points");
    }
    Ok(points.to_vec())
}

fn count(len: usize, name: &str) -> Result<i32, StatusCode> {
    i32::try_from(len).map_err(|_| {
        set_last_error(&format!("{name} do not fit an i32 count"));
        StatusCode::InternalError
    })
}

/// The scalar fields of `shape` and its point count.
fn shape_to_ffi(shape: &ColliderShape2D) -> Result<(FfiColliderShape2D, i32), StatusCode> {
    let mut ffi = FfiColliderShape2D {
        kind: FfiColliderShapeKind2D::BOX,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        radius: 0.0,
        half_height: 0.0,
        half_extents: Vector2::ZERO,
    };
    let mut points = 0;
    match shape {
        ColliderShape2D::Circle { radius } => {
            ffi.kind = FfiColliderShapeKind2D::CIRCLE;
            ffi.radius = *radius;
        }
        ColliderShape2D::Box { half_extents } => ffi.half_extents = half_extents.to_script(),
        ColliderShape2D::Capsule { half_height, radius } => {
            ffi.kind = FfiColliderShapeKind2D::CAPSULE;
            ffi.half_height = *half_height;
            ffi.radius = *radius;
        }
        ColliderShape2D::Polygon { vertices } => {
            ffi.kind = FfiColliderShapeKind2D::POLYGON;
            points = count(vertices.len(), "polygon vertices")?;
        }
        ColliderShape2D::Edge { points: edge } => {
            ffi.kind = FfiColliderShapeKind2D::EDGE;
            points = count(edge.len(), "edge points")?;
        }
        _ => {
            set_last_error("collider shape has no C ABI form");
            return Err(StatusCode::Unsupported);
        }
    }
    Ok((ffi, points))
}

/// The polygon vertices or edge points of `shape`; none for every other shape.
fn shape_points(shape: &ColliderShape2D) -> &[Vec2] {
    match shape {
        ColliderShape2D::Polygon { vertices } => vertices,
        ColliderShape2D::Edge { points } => points,
        _ => &[],
    }
}

/// Run `read` on the entity's `Collider2D` as a script sees it.
fn read_collider<T>(entity: FfiEntity, read: impl FnOnce(&Collider2D) -> T) -> Result<T, StatusCode> {
    checked_write::read_component_with(Entity::from(entity), COLLIDER_OVERLAY_KEY, MISSING_COLLIDER, read)
}

/// Write the kind and scalar fields of the entity's `Collider2D` shape to
/// `out_shape`, and how many points it holds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider2d_get_shape(
    entity: FfiEntity,
    out_shape: Out<'_, FfiColliderShape2D>,
    out_point_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [
            ("out_shape", out_shape.is_null()),
            ("out_point_count", out_point_count.is_null()),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        match read_collider(entity, |collider| shape_to_ffi(collider.shape())).flatten() {
            Ok((shape, points)) => {
                out_shape.write(shape);
                out_point_count.write(points);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Copy the polygon vertices or edge points of the entity's `Collider2D`
/// shape. `point_count` must be the count `acacia_collider2d_get_shape`
/// reports.
///
/// # Safety
///
/// `out_points` comes with `point_count` writable slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider2d_get_shape_points(
    entity: FfiEntity,
    out_points: *mut Vec2,
    point_count: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out_points` with `point_count` slots.
        let out = match unsafe { out_slice(out_points, point_count) } {
            Ok(slots) => slots,
            Err(err) => return report("out_points", err),
        };
        read_collider(entity, |collider| {
            let points = shape_points(collider.shape());
            if out.len() != points.len() {
                set_last_error("shape point count differs from acacia_collider2d_get_shape");
                return StatusCode::InvalidArgument;
            }
            let _ = copy_exact(out, points);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Replace the shape of the entity's `Collider2D`. A polygon reads its
/// vertices and an edge its points from `points`.
///
/// # Safety
///
/// `points` comes with `point_count` readable values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider2d_set_shape(
    entity: FfiEntity,
    shape: In<'_, FfiColliderShape2D>,
    points: *const Vec2,
    point_count: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `points` with `point_count` values.
        let args = unsafe { ShapeArgs::read(shape, points, point_count) };
        let shape = match args.and_then(|args| args.to_shape()) {
            Ok(shape) => shape,
            Err(status) => return status,
        };
        checked_write::write_component(
            Entity::from(entity),
            COLLIDER_OVERLAY_KEY,
            MISSING_COLLIDER,
            |_: &Collider2D| Ok::<_, Infallible>(shape),
            |collider: &mut Collider2D, shape| collider.set_shape(shape),
        )
    })
}
