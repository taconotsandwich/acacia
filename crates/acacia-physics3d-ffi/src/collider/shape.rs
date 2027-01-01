use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
use core::convert::Infallible;

use acacia_ffi_abi::{ArgError, In, Out, copy_exact, out_slice, required, slice};
use acacia_physics3d::{Collider3D, ColliderShape3D};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::{
    invalid_arg, require_finite_vec3, require_non_negative, require_positive, require_positive_vec3,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec3;

use super::{COLLIDER_OVERLAY_KEY, MISSING_COLLIDER};
use crate::ffi_types::{FfiColliderShape3D, FfiColliderShapeKind3D};

/// A collider shape as a script passes it: the scalar fields and the
/// borrowed point, index and height buffers.
pub(crate) struct ShapeArgs<'a> {
    shape: &'a FfiColliderShape3D,
    points: &'a [Vec3],
    indices: &'a [u32],
    heights: &'a [f32],
}

impl<'a> ShapeArgs<'a> {
    /// Borrow the shape arguments of an export.
    ///
    /// # Safety
    ///
    /// Each pointer comes with its count as [`slice`] requires.
    pub(crate) unsafe fn read(
        shape: In<'a, FfiColliderShape3D>,
        points: *const Vec3,
        point_count: i32,
        indices: *const u32,
        index_count: i32,
        heights: *const f32,
        height_count: i32,
    ) -> Result<Self, StatusCode> {
        let shape = required(shape).map_err(|err| report("shape", err))?;
        // SAFETY: the caller passes `points` with `point_count` values.
        let points = unsafe { slice(points, point_count) }.map_err(|err| report("points", err))?;
        // SAFETY: the caller passes `indices` with `index_count` values.
        let indices = unsafe { slice(indices, index_count) }.map_err(|err| report("indices", err))?;
        // SAFETY: the caller passes `heights` with `height_count` values.
        let heights = unsafe { slice(heights, height_count) }.map_err(|err| report("heights", err))?;
        Ok(Self {
            shape,
            points,
            indices,
            heights,
        })
    }

    /// The collider shape these arguments describe, validated.
    pub(crate) fn to_shape(&self) -> Result<ColliderShape3D, StatusCode> {
        let shape = self.shape;
        let kind = shape.kind;
        if kind == FfiColliderShapeKind3D::SPHERE {
            Ok(ColliderShape3D::Sphere {
                radius: require_positive(shape.radius, "sphere radius")?,
            })
        } else if kind == FfiColliderShapeKind3D::BOX {
            Ok(ColliderShape3D::Box {
                half_extents: require_positive_vec3(shape.half_extents.to_glam(), "box half extents")?,
            })
        } else if kind == FfiColliderShapeKind3D::CAPSULE {
            Ok(ColliderShape3D::Capsule {
                half_height: require_non_negative(shape.half_height, "capsule half height")?,
                radius: require_positive(shape.radius, "capsule radius")?,
            })
        } else if kind == FfiColliderShapeKind3D::CYLINDER {
            Ok(ColliderShape3D::Cylinder {
                half_height: require_positive(shape.half_height, "cylinder half height")?,
                radius: require_positive(shape.radius, "cylinder radius")?,
            })
        } else if kind == FfiColliderShapeKind3D::CONE {
            Ok(ColliderShape3D::Cone {
                half_height: require_positive(shape.half_height, "cone half height")?,
                radius: require_positive(shape.radius, "cone radius")?,
            })
        } else if kind == FfiColliderShapeKind3D::CONVEX_HULL {
            Ok(ColliderShape3D::ConvexHull {
                points: finite_points(self.points, "convex hull points")?,
            })
        } else if kind == FfiColliderShapeKind3D::MESH {
            let vertices = finite_points(self.points, "mesh vertices")?;
            Ok(ColliderShape3D::Mesh {
                indices: triangles(self.indices, vertices.len())?,
                vertices,
            })
        } else if kind == FfiColliderShapeKind3D::HEIGHTFIELD {
            Ok(ColliderShape3D::Heightfield {
                heights: height_rows(self.heights, shape.rows, shape.cols)?,
                scale: require_positive_vec3(shape.scale.to_glam(), "heightfield scale")?,
            })
        } else {
            invalid_arg("collider shape kind is not a ColliderShapeKind3D")
        }
    }
}

fn finite_points(points: &[Vec3], name: &str) -> Result<Vec<Vec3>, StatusCode> {
    if points.is_empty() {
        return invalid_arg(&format!("{name} must not be empty"));
    }
    for point in points {
        require_finite_vec3(*point, name)?;
    }
    Ok(points.to_vec())
}

fn triangles(indices: &[u32], vertex_count: usize) -> Result<Vec<[u32; 3]>, StatusCode> {
    if indices.is_empty() || !indices.len().is_multiple_of(3) {
        return invalid_arg("mesh indices must be a non-empty multiple of three");
    }
    if indices.iter().any(|&index| index as usize >= vertex_count) {
        return invalid_arg("mesh indices must name existing vertices");
    }
    Ok(indices.as_chunks::<3>().0.to_vec())
}

fn height_rows(heights: &[f32], rows: i32, cols: i32) -> Result<Vec<Vec<f32>>, StatusCode> {
    let (Ok(rows), Ok(cols)) = (usize::try_from(rows), usize::try_from(cols)) else {
        return invalid_arg("heightfield rows and cols must not be negative");
    };
    if rows == 0 || cols == 0 {
        return invalid_arg("heightfield needs at least one row and one column");
    }
    if rows.checked_mul(cols) != Some(heights.len()) {
        return invalid_arg("heightfield heights must hold rows * cols values");
    }
    if heights.iter().any(|height| !height.is_finite()) {
        return invalid_arg("heightfield heights must be finite");
    }
    Ok(heights.chunks_exact(cols).map(<[f32]>::to_vec).collect())
}

fn count(len: usize, name: &str) -> Result<i32, StatusCode> {
    i32::try_from(len).map_err(|_| {
        set_last_error(&format!("{name} do not fit an i32 count"));
        StatusCode::InternalError
    })
}

/// The scalar fields of `shape` and its point and index counts.
fn shape_to_ffi(shape: &ColliderShape3D) -> Result<(FfiColliderShape3D, i32, i32), StatusCode> {
    let mut ffi = FfiColliderShape3D {
        kind: FfiColliderShapeKind3D::BOX,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        radius: 0.0,
        half_height: 0.0,
        half_extents: Vector3::ZERO,
        scale: Vector3::ZERO,
        rows: 0,
        cols: 0,
    };
    let mut points = 0;
    let mut indices = 0;
    match shape {
        ColliderShape3D::Sphere { radius } => {
            ffi.kind = FfiColliderShapeKind3D::SPHERE;
            ffi.radius = *radius;
        }
        ColliderShape3D::Box { half_extents } => ffi.half_extents = half_extents.to_script(),
        ColliderShape3D::Capsule { half_height, radius } => {
            ffi.kind = FfiColliderShapeKind3D::CAPSULE;
            ffi.half_height = *half_height;
            ffi.radius = *radius;
        }
        ColliderShape3D::Cylinder { half_height, radius } => {
            ffi.kind = FfiColliderShapeKind3D::CYLINDER;
            ffi.half_height = *half_height;
            ffi.radius = *radius;
        }
        ColliderShape3D::Cone { half_height, radius } => {
            ffi.kind = FfiColliderShapeKind3D::CONE;
            ffi.half_height = *half_height;
            ffi.radius = *radius;
        }
        ColliderShape3D::ConvexHull { points: hull } => {
            ffi.kind = FfiColliderShapeKind3D::CONVEX_HULL;
            points = count(hull.len(), "convex hull points")?;
        }
        ColliderShape3D::Mesh {
            vertices,
            indices: triangles,
        } => {
            ffi.kind = FfiColliderShapeKind3D::MESH;
            points = count(vertices.len(), "mesh vertices")?;
            indices = count(triangles.len().saturating_mul(3), "mesh indices")?;
        }
        ColliderShape3D::Heightfield { heights, scale } => {
            ffi.kind = FfiColliderShapeKind3D::HEIGHTFIELD;
            let cols = heights.first().map_or(0, Vec::len);
            if heights.iter().any(|row| row.len() != cols) {
                set_last_error("heightfield rows differ in length");
                return Err(StatusCode::InternalError);
            }
            ffi.rows = count(heights.len(), "heightfield rows")?;
            ffi.cols = count(cols, "heightfield cols")?;
            ffi.scale = scale.to_script();
        }
        _ => {
            set_last_error("collider shape has no C ABI form");
            return Err(StatusCode::Unsupported);
        }
    }
    Ok((ffi, points, indices))
}

/// Run `read` on the entity's `Collider3D` as a script sees it.
fn read_collider<T>(entity: FfiEntity, read: impl FnOnce(&Collider3D) -> T) -> Result<T, StatusCode> {
    checked_write::read_component_with(Entity::from(entity), COLLIDER_OVERLAY_KEY, MISSING_COLLIDER, read)
}

/// Write the kind and scalar fields of the entity's `Collider3D` shape to
/// `out_shape`, and how many points and indices it holds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider3d_get_shape(
    entity: FfiEntity,
    out_shape: Out<'_, FfiColliderShape3D>,
    out_point_count: Out<'_, i32>,
    out_index_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [
            ("out_shape", out_shape.is_null()),
            ("out_point_count", out_point_count.is_null()),
            ("out_index_count", out_index_count.is_null()),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        let shape = read_collider(entity, |collider| shape_to_ffi(collider.shape())).flatten();
        match shape {
            Ok((shape, points, indices)) => {
                out_shape.write(shape);
                out_point_count.write(points);
                out_index_count.write(indices);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Copy the points, mesh indices and heights of the entity's `Collider3D`
/// shape.
///
/// # Safety
///
/// Each output pointer comes with its count of writable slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider3d_get_shape_data(
    entity: FfiEntity,
    out_points: *mut Vec3,
    point_count: i32,
    out_indices: *mut u32,
    index_count: i32,
    out_heights: *mut f32,
    height_count: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out_points` with `point_count` slots.
        let points_out = match unsafe { out_slice(out_points, point_count) } {
            Ok(slots) => slots,
            Err(err) => return report("out_points", err),
        };
        // SAFETY: the caller passes `out_indices` with `index_count` slots.
        let indices_out = match unsafe { out_slice(out_indices, index_count) } {
            Ok(slots) => slots,
            Err(err) => return report("out_indices", err),
        };
        // SAFETY: the caller passes `out_heights` with `height_count` slots.
        let heights_out = match unsafe { out_slice(out_heights, height_count) } {
            Ok(slots) => slots,
            Err(err) => return report("out_heights", err),
        };
        read_collider(entity, |collider| {
            let (points, indices, heights): (&[Vec3], Vec<u32>, Vec<f32>) = match collider.shape() {
                ColliderShape3D::ConvexHull { points } => (points, Vec::new(), Vec::new()),
                ColliderShape3D::Mesh { vertices, indices } => (vertices, indices.concat(), Vec::new()),
                ColliderShape3D::Heightfield { heights, .. } => (&[], Vec::new(), heights.concat()),
                _ => (&[], Vec::new(), Vec::new()),
            };
            let fits = points_out.len() == points.len()
                && indices_out.len() == indices.len()
                && heights_out.len() == heights.len();
            if !fits {
                set_last_error("shape data counts differ from acacia_collider3d_get_shape");
                return StatusCode::InvalidArgument;
            }
            let _ = copy_exact(points_out, points);
            let _ = copy_exact(indices_out, &indices);
            let _ = copy_exact(heights_out, &heights);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Replace the shape of the entity's `Collider3D`.
///
/// # Safety
///
/// Each input pointer comes with its count of readable values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider3d_set_shape(
    entity: FfiEntity,
    shape: In<'_, FfiColliderShape3D>,
    points: *const Vec3,
    point_count: i32,
    indices: *const u32,
    index_count: i32,
    heights: *const f32,
    height_count: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes each pointer with its count.
        let args = unsafe { ShapeArgs::read(shape, points, point_count, indices, index_count, heights, height_count) };
        let shape = match args.and_then(|args| args.to_shape()) {
            Ok(shape) => shape,
            Err(status) => return status,
        };
        checked_write::write_component(
            Entity::from(entity),
            COLLIDER_OVERLAY_KEY,
            MISSING_COLLIDER,
            |_: &Collider3D| Ok::<_, Infallible>(shape),
            |collider: &mut Collider3D, shape| collider.set_shape(shape),
        )
    })
}
