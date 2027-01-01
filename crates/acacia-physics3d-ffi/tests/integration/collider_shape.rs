//! The `Collider3D` shape exports: every shape kind through set and get, the
//! shape data buffers and their counts, and each shape a script cannot set.

use std::ptr;

use acacia_core::Vector3;
use acacia_ffi_abi::Out;
use acacia_physics3d::{Collider3D, ColliderShape3D};
use acacia_physics3d_ffi::collider::{
    acacia_collider3d_get_shape, acacia_collider3d_get_shape_data, acacia_collider3d_set_shape,
};
use acacia_physics3d_ffi::ffi_types::{FfiColliderShape3D, FfiColliderShapeKind3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::collider::{setup_world, spawn_collider, stored};
use crate::{blank_shape, box_shape, count, rounded_shape, sphere_shape};

/// A kind that names no collider shape.
const UNKNOWN_KIND: FfiColliderShapeKind3D = FfiColliderShapeKind3D(8);

/// A point no shape holds, which an output slot starts from.
const UNWRITTEN_POINT: Vector3 = Vector3::splat(-7.0);

/// An index no shape holds, which an output slot starts from.
const UNWRITTEN_INDEX: u32 = u32::MAX;

/// A height no shape holds, which an output slot starts from.
const UNWRITTEN_HEIGHT: f32 = -7.0;

/// The point, index and height buffers that go with a shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShapeData {
    pub(crate) points: Vec<Vector3>,
    pub(crate) indices: Vec<u32>,
    pub(crate) heights: Vec<f32>,
}

/// Calls `acacia_collider3d_set_shape` with raw buffer pointers and counts.
///
/// # Safety
///
/// Each pointer comes with its count as the export requires.
unsafe fn set_shape_raw(
    entity: FfiEntity,
    shape: Option<&FfiColliderShape3D>,
    points: (*const Vector3, i32),
    indices: (*const u32, i32),
    heights: (*const f32, i32),
) -> StatusCode {
    // SAFETY: the caller passes each pointer with its count.
    unsafe {
        acacia_collider3d_set_shape(
            entity, shape, points.0, points.1, indices.0, indices.1, heights.0, heights.1,
        )
    }
}

/// Calls `acacia_collider3d_set_shape` with `shape` and the buffers of `data`.
pub(crate) fn set_shape(entity: FfiEntity, shape: &FfiColliderShape3D, data: &ShapeData) -> StatusCode {
    let points = (data.points.as_ptr(), count(&data.points));
    let indices = (data.indices.as_ptr(), count(&data.indices));
    let heights = (data.heights.as_ptr(), count(&data.heights));
    // SAFETY: each pointer comes with the length of the buffer it points into.
    unsafe { set_shape_raw(entity, Some(shape), points, indices, heights) }
}

/// The shape `acacia_collider3d_get_shape` reports for `entity`, with its
/// point and index counts.
pub(crate) fn shape_of(entity: FfiEntity) -> Result<(FfiColliderShape3D, i32, i32), StatusCode> {
    let mut shape = blank_shape(UNKNOWN_KIND);
    let mut points = -1;
    let mut indices = -1;
    let status = acacia_collider3d_get_shape(
        entity,
        Out::from(&mut shape),
        Out::from(&mut points),
        Out::from(&mut indices),
    );
    match status {
        StatusCode::Ok => Ok((shape, points, indices)),
        status => Err(status),
    }
}

/// Buffers of the given lengths whose every slot holds a value no shape holds.
fn unwritten(points: usize, indices: usize, heights: usize) -> ShapeData {
    ShapeData {
        points: vec![UNWRITTEN_POINT; points],
        indices: vec![UNWRITTEN_INDEX; indices],
        heights: vec![UNWRITTEN_HEIGHT; heights],
    }
}

/// Calls `acacia_collider3d_get_shape_data` with buffers of the given lengths
/// and returns its status and what the buffers hold afterwards.
pub(crate) fn shape_data(entity: FfiEntity, points: usize, indices: usize, heights: usize) -> (StatusCode, ShapeData) {
    let mut data = unwritten(points, indices, heights);
    let (point_count, index_count, height_count) = (count(&data.points), count(&data.indices), count(&data.heights));
    // SAFETY: each pointer comes with the length of the buffer it points into.
    let status = unsafe {
        acacia_collider3d_get_shape_data(
            entity,
            data.points.as_mut_ptr(),
            point_count,
            data.indices.as_mut_ptr(),
            index_count,
            data.heights.as_mut_ptr(),
            height_count,
        )
    };
    (status, data)
}

fn heightfield(rows: i32, cols: i32, scale: Vector3) -> FfiColliderShape3D {
    FfiColliderShape3D {
        rows,
        cols,
        scale,
        ..blank_shape(FfiColliderShapeKind3D::HEIGHTFIELD)
    }
}

fn points(points: &[Vector3]) -> ShapeData {
    ShapeData {
        points: points.to_vec(),
        ..ShapeData::default()
    }
}

fn mesh(vertices: &[Vector3], indices: &[u32]) -> ShapeData {
    ShapeData {
        points: vertices.to_vec(),
        indices: indices.to_vec(),
        ..ShapeData::default()
    }
}

fn heights(heights: &[f32]) -> ShapeData {
    ShapeData {
        heights: heights.to_vec(),
        ..ShapeData::default()
    }
}

const TRIANGLE: [Vector3; 3] = [Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y];

/// A shape a script sets, the buffers it passes with it, and the shape the
/// collider then holds.
struct Accepted {
    shape: FfiColliderShape3D,
    data: ShapeData,
    stored: ColliderShape3D,
}

fn accepted_shapes() -> Vec<Accepted> {
    let tetrahedron = [Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z];
    let quad = [
        Vector3::ZERO,
        Vector3::UNIT_X,
        Vector3::new(1.0, 0.0, 1.0),
        Vector3::UNIT_Z,
    ];
    vec![
        Accepted {
            shape: sphere_shape(0.75),
            data: ShapeData::default(),
            stored: ColliderShape3D::Sphere { radius: 0.75 },
        },
        Accepted {
            shape: box_shape(Vector3::new(1.0, 2.0, 3.0)),
            data: ShapeData::default(),
            stored: ColliderShape3D::Box {
                half_extents: Vector3::new(1.0, 2.0, 3.0),
            },
        },
        Accepted {
            shape: rounded_shape(FfiColliderShapeKind3D::CAPSULE, 1.5, 0.4),
            data: ShapeData::default(),
            stored: ColliderShape3D::Capsule {
                half_height: 1.5,
                radius: 0.4,
            },
        },
        Accepted {
            shape: rounded_shape(FfiColliderShapeKind3D::CYLINDER, 1.25, 0.6),
            data: ShapeData::default(),
            stored: ColliderShape3D::Cylinder {
                half_height: 1.25,
                radius: 0.6,
            },
        },
        Accepted {
            shape: rounded_shape(FfiColliderShapeKind3D::CONE, 2.0, 0.75),
            data: ShapeData::default(),
            stored: ColliderShape3D::Cone {
                half_height: 2.0,
                radius: 0.75,
            },
        },
        Accepted {
            shape: blank_shape(FfiColliderShapeKind3D::CONVEX_HULL),
            data: points(&tetrahedron),
            stored: ColliderShape3D::ConvexHull {
                points: tetrahedron.to_vec(),
            },
        },
        Accepted {
            shape: blank_shape(FfiColliderShapeKind3D::MESH),
            data: mesh(&quad, &[0, 1, 2, 0, 2, 3]),
            stored: ColliderShape3D::Mesh {
                vertices: quad.to_vec(),
                indices: vec![[0, 1, 2], [0, 2, 3]],
            },
        },
        Accepted {
            shape: heightfield(2, 3, Vector3::new(10.0, 1.0, 20.0)),
            data: heights(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
            stored: ColliderShape3D::Heightfield {
                heights: vec![vec![0.0, 1.0, 2.0], vec![3.0, 4.0, 5.0]],
                scale: Vector3::new(10.0, 1.0, 20.0),
            },
        },
    ]
}

#[test]
fn every_shape_kind_round_trips_through_set_and_get() {
    let mut world = setup_world();
    let start = Collider3D::default().with_friction(0.2).with_is_trigger(true);
    let cases = accepted_shapes();
    let entities: Vec<FfiEntity> = cases
        .iter()
        .map(|_| spawn_collider(&mut world, start.clone()))
        .collect();
    enter_world(&mut world, |scope| {
        for (case, &entity) in cases.iter().zip(&entities) {
            let name = &case.stored;
            assert_eq!(set_shape(entity, &case.shape, &case.data), StatusCode::Ok, "{name:?}");
            assert_eq!(
                shape_of(entity),
                Ok((case.shape, count(&case.data.points), count(&case.data.indices))),
                "{name:?}"
            );
            let lengths = (case.data.points.len(), case.data.indices.len(), case.data.heights.len());
            assert_eq!(
                shape_data(entity, lengths.0, lengths.1, lengths.2),
                (StatusCode::Ok, case.data.clone()),
                "{name:?}"
            );
            assert_eq!(
                stored(scope, entity),
                Some(start.clone().with_shape(case.stored.clone())),
                "set_shape writes the shape and keeps the properties"
            );
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_primitive_shape_passes_null_buffers() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider3D::default());
    enter_world(&mut world, |scope| {
        let shape = sphere_shape(0.5);
        // SAFETY: every count is zero, so no buffer pointer is read.
        let status = unsafe {
            set_shape_raw(
                entity,
                Some(&shape),
                (ptr::null(), 0),
                (ptr::null(), 0),
                (ptr::null(), 0),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: every count is zero, so no buffer pointer is written.
        let status = unsafe {
            acacia_collider3d_get_shape_data(entity, ptr::null_mut(), 0, ptr::null_mut(), 0, ptr::null_mut(), 0)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            stored(scope, entity).map(|collider| collider.shape().clone()),
            Some(ColliderShape3D::Sphere { radius: 0.5 })
        );
    })
    .expect("no world is bound");
}

/// A shape `acacia_collider3d_set_shape` refuses, the buffers passed with it,
/// and the error it records.
struct Rejected {
    shape: FfiColliderShape3D,
    data: ShapeData,
    error: &'static str,
}

impl Rejected {
    fn new(shape: FfiColliderShape3D, data: ShapeData, error: &'static str) -> Self {
        Self { shape, data, error }
    }
}

fn rejected_shapes() -> Vec<Rejected> {
    use FfiColliderShapeKind3D as Kind;
    let none = ShapeData::default;
    let grid = || heights(&[0.0; 4]);
    vec![
        Rejected::new(
            sphere_shape(0.0),
            none(),
            "sphere radius must be finite and greater than zero",
        ),
        Rejected::new(
            box_shape(Vector3::new(1.0, 0.0, 1.0)),
            none(),
            "box half extents components must be greater than zero",
        ),
        Rejected::new(
            box_shape(Vector3::new(1.0, f32::NAN, 1.0)),
            none(),
            "box half extents must contain only finite values",
        ),
        Rejected::new(
            rounded_shape(Kind::CAPSULE, -0.5, 0.5),
            none(),
            "capsule half height must be finite and non-negative",
        ),
        Rejected::new(
            rounded_shape(Kind::CAPSULE, 0.5, 0.0),
            none(),
            "capsule radius must be finite and greater than zero",
        ),
        Rejected::new(
            rounded_shape(Kind::CYLINDER, 0.0, 0.5),
            none(),
            "cylinder half height must be finite and greater than zero",
        ),
        Rejected::new(
            rounded_shape(Kind::CYLINDER, 0.5, 0.0),
            none(),
            "cylinder radius must be finite and greater than zero",
        ),
        Rejected::new(
            rounded_shape(Kind::CONE, 0.0, 0.5),
            none(),
            "cone half height must be finite and greater than zero",
        ),
        Rejected::new(
            rounded_shape(Kind::CONE, 0.5, 0.0),
            none(),
            "cone radius must be finite and greater than zero",
        ),
        Rejected::new(
            blank_shape(Kind::CONVEX_HULL),
            none(),
            "convex hull points must not be empty",
        ),
        Rejected::new(
            blank_shape(Kind::CONVEX_HULL),
            points(&[
                Vector3::ZERO,
                Vector3::new(f32::NAN, 0.0, 0.0),
                Vector3::UNIT_Y,
                Vector3::UNIT_Z,
            ]),
            "convex hull points must contain only finite values",
        ),
        Rejected::new(blank_shape(Kind::MESH), none(), "mesh vertices must not be empty"),
        Rejected::new(
            blank_shape(Kind::MESH),
            mesh(
                &[Vector3::ZERO, Vector3::new(f32::INFINITY, 0.0, 0.0), Vector3::UNIT_Y],
                &[0, 1, 2],
            ),
            "mesh vertices must contain only finite values",
        ),
        Rejected::new(
            blank_shape(Kind::MESH),
            mesh(&TRIANGLE, &[]),
            "mesh indices must be a non-empty multiple of three",
        ),
        Rejected::new(
            blank_shape(Kind::MESH),
            mesh(&TRIANGLE, &[0, 1, 2, 0]),
            "mesh indices must be a non-empty multiple of three",
        ),
        Rejected::new(
            blank_shape(Kind::MESH),
            mesh(&TRIANGLE, &[0, 1, 3]),
            "mesh indices must name existing vertices",
        ),
        Rejected::new(
            heightfield(-1, 2, Vector3::ONE),
            grid(),
            "heightfield rows and cols must not be negative",
        ),
        Rejected::new(
            heightfield(2, -1, Vector3::ONE),
            grid(),
            "heightfield rows and cols must not be negative",
        ),
        Rejected::new(
            heightfield(0, 0, Vector3::ONE),
            none(),
            "heightfield needs at least one row and one column",
        ),
        Rejected::new(
            heightfield(2, 0, Vector3::ONE),
            grid(),
            "heightfield needs at least one row and one column",
        ),
        Rejected::new(
            heightfield(0, 2, Vector3::ONE),
            grid(),
            "heightfield needs at least one row and one column",
        ),
        Rejected::new(
            heightfield(2, 2, Vector3::ONE),
            heights(&[0.0; 3]),
            "heightfield heights must hold rows * cols values",
        ),
        // `i32::MAX * i32::MAX` heights cannot be in a four-value buffer, so the
        // grid is refused without reading past the buffer.
        Rejected::new(
            heightfield(i32::MAX, i32::MAX, Vector3::ONE),
            grid(),
            "heightfield heights must hold rows * cols values",
        ),
        Rejected::new(
            heightfield(2, 2, Vector3::ONE),
            heights(&[0.0, f32::NAN, 0.0, 0.0]),
            "heightfield heights must be finite",
        ),
        Rejected::new(
            heightfield(2, 2, Vector3::new(1.0, 0.0, 1.0)),
            grid(),
            "heightfield scale components must be greater than zero",
        ),
        Rejected::new(
            blank_shape(UNKNOWN_KIND),
            none(),
            "collider shape kind is not a ColliderShapeKind3D",
        ),
    ]
}

#[test]
fn set_shape_rejects_each_invalid_shape_and_keeps_the_collider() {
    let mut world = setup_world();
    let start = Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.25 });
    let entity = spawn_collider(&mut world, start.clone());
    enter_world(&mut world, |scope| {
        for case in rejected_shapes() {
            let error = case.error;
            assert_eq!(
                set_shape(entity, &case.shape, &case.data),
                StatusCode::InvalidArgument,
                "{error}"
            );
            assert_eq!(peek_last_error(), error);
            assert_eq!(stored(scope, entity), Some(start.clone()), "{error}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn set_shape_rejects_bad_buffers_and_keeps_the_collider() {
    let mut world = setup_world();
    let start = Collider3D::default();
    let entity = spawn_collider(&mut world, start.clone());
    let vertex_buffer = TRIANGLE;
    let index_buffer = [0_u32, 1, 2];
    let height_buffer = [0.0_f32; 4];
    let mesh = blank_shape(FfiColliderShapeKind3D::MESH);
    let field = heightfield(2, 2, Vector3::ONE);
    let vertices = (vertex_buffer.as_ptr(), 3);
    let triangle = (index_buffer.as_ptr(), 3);
    enter_world(&mut world, |scope| {
        let cases: &[(&dyn Fn() -> StatusCode, &str)] = &[
            (
                // SAFETY: the shape is null, which the export refuses before
                // reading a buffer; `vertices` and `triangle` hold three values.
                &|| unsafe { set_shape_raw(entity, None, vertices, triangle, (ptr::null(), 0)) },
                "shape: null pointer",
            ),
            (
                // SAFETY: the points are null with a count of three, which the
                // export refuses before reading; `triangle` holds three indices.
                &|| unsafe { set_shape_raw(entity, Some(&mesh), (ptr::null(), 3), triangle, (ptr::null(), 0)) },
                "points: null pointer with length 3",
            ),
            (
                // SAFETY: the indices are null with a count of three, which the
                // export refuses before reading; `vertices` holds three points.
                &|| unsafe { set_shape_raw(entity, Some(&mesh), vertices, (ptr::null(), 3), (ptr::null(), 0)) },
                "indices: null pointer with length 3",
            ),
            (
                // SAFETY: the heights are null with a count of four, which the
                // export refuses before reading; the other counts are zero.
                &|| unsafe {
                    set_shape_raw(
                        entity,
                        Some(&field),
                        (ptr::null(), 0),
                        (ptr::null(), 0),
                        (ptr::null(), 4),
                    )
                },
                "heights: null pointer with length 4",
            ),
            (
                // SAFETY: the point count is negative, which the export refuses
                // before reading; `triangle` holds three indices.
                &|| unsafe {
                    set_shape_raw(
                        entity,
                        Some(&mesh),
                        (vertex_buffer.as_ptr(), -1),
                        triangle,
                        (ptr::null(), 0),
                    )
                },
                "points: negative length -1",
            ),
            (
                // SAFETY: the height count is negative, which the export refuses
                // before reading; the other counts are zero.
                &|| unsafe {
                    set_shape_raw(
                        entity,
                        Some(&field),
                        (ptr::null(), 0),
                        (ptr::null(), 0),
                        (height_buffer.as_ptr(), -4),
                    )
                },
                "heights: negative length -4",
            ),
        ];
        for &(call, error) in cases {
            assert_eq!(call(), StatusCode::InvalidArgument, "{error}");
            assert_eq!(peek_last_error(), error);
            assert_eq!(stored(scope, entity), Some(start.clone()), "{error}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn get_shape_refuses_a_heightfield_with_ragged_rows() {
    let mut world = setup_world();
    let ragged = ColliderShape3D::Heightfield {
        heights: vec![vec![0.0, 1.0], vec![2.0]],
        scale: Vector3::ONE,
    };
    let entity = spawn_collider(&mut world, Collider3D::default().with_shape(ragged));
    enter_world(&mut world, |_| {
        assert_eq!(shape_of(entity), Err(StatusCode::InternalError));
        assert_eq!(peek_last_error(), "heightfield rows differ in length");
    })
    .expect("no world is bound");
}

#[test]
fn get_shape_rejects_null_outputs() {
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, Collider3D::default());
    enter_world(&mut world, |_| {
        let mut shape = blank_shape(UNKNOWN_KIND);
        let mut points = -1;
        let mut indices = -1;
        assert_eq!(
            acacia_collider3d_get_shape(entity, Out::null(), Out::from(&mut points), Out::from(&mut indices)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_shape: null pointer");
        assert_eq!(
            acacia_collider3d_get_shape(entity, Out::from(&mut shape), Out::null(), Out::from(&mut indices)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_point_count: null pointer");
        assert_eq!(
            acacia_collider3d_get_shape(entity, Out::from(&mut shape), Out::from(&mut points), Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_index_count: null pointer");
        assert_eq!(
            (shape, points, indices),
            (blank_shape(UNKNOWN_KIND), -1, -1),
            "a refused read writes nothing"
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_shape_data_rejects_bad_output_buffers() {
    let mut world = setup_world();
    let triangle = ColliderShape3D::Mesh {
        vertices: TRIANGLE.to_vec(),
        indices: vec![[0, 1, 2]],
    };
    let entity = spawn_collider(&mut world, Collider3D::default().with_shape(triangle));
    enter_world(&mut world, |_| {
        let mut points = [UNWRITTEN_POINT; 3];
        let mut indices = [UNWRITTEN_INDEX; 3];
        let (points_out, indices_out) = (points.as_mut_ptr(), indices.as_mut_ptr());
        let cases: &[(&dyn Fn() -> StatusCode, &str)] = &[
            (
                // SAFETY: the points are null with a count of three, which the
                // export refuses before writing; `indices_out` has three slots.
                &|| unsafe {
                    acacia_collider3d_get_shape_data(entity, ptr::null_mut(), 3, indices_out, 3, ptr::null_mut(), 0)
                },
                "out_points: null pointer with length 3",
            ),
            (
                // SAFETY: the indices are null with a count of three, which the
                // export refuses before writing; `points_out` has three slots.
                &|| unsafe {
                    acacia_collider3d_get_shape_data(entity, points_out, 3, ptr::null_mut(), 3, ptr::null_mut(), 0)
                },
                "out_indices: null pointer with length 3",
            ),
            (
                // SAFETY: the heights are null with a count of two, which the
                // export refuses before writing; the other buffers have three
                // slots each.
                &|| unsafe {
                    acacia_collider3d_get_shape_data(entity, points_out, 3, indices_out, 3, ptr::null_mut(), 2)
                },
                "out_heights: null pointer with length 2",
            ),
            (
                // SAFETY: the point count is negative, which the export refuses
                // before writing; `indices_out` has three slots.
                &|| unsafe {
                    acacia_collider3d_get_shape_data(entity, points_out, -1, indices_out, 3, ptr::null_mut(), 0)
                },
                "out_points: negative length -1",
            ),
        ];
        for &(call, error) in cases {
            assert_eq!(call(), StatusCode::InvalidArgument, "{error}");
            assert_eq!(peek_last_error(), error);
        }
        assert_eq!(points, [UNWRITTEN_POINT; 3], "a refused copy writes no point");
        assert_eq!(indices, [UNWRITTEN_INDEX; 3], "a refused copy writes no index");
    })
    .expect("no world is bound");
}

#[test]
fn shape_data_counts_must_match_get_shape() {
    let mut world = setup_world();
    let primitive = spawn_collider(&mut world, Collider3D::default());
    let triangle = spawn_collider(
        &mut world,
        Collider3D::default().with_shape(ColliderShape3D::Mesh {
            vertices: TRIANGLE.to_vec(),
            indices: vec![[0, 1, 2]],
        }),
    );
    let field = spawn_collider(
        &mut world,
        Collider3D::default().with_shape(ColliderShape3D::Heightfield {
            heights: vec![vec![0.0, 1.0], vec![2.0, 3.0]],
            scale: Vector3::ONE,
        }),
    );
    enter_world(&mut world, |_| {
        for (entity, points, indices, heights) in [
            (primitive, 1, 0, 0),
            (primitive, 0, 1, 0),
            (primitive, 0, 0, 1),
            (triangle, 2, 3, 0),
            (triangle, 4, 3, 0),
            (triangle, 3, 2, 0),
            (triangle, 3, 4, 0),
            (triangle, 3, 3, 1),
            (field, 0, 0, 3),
            (field, 0, 0, 5),
            (field, 1, 0, 4),
            (field, 0, 1, 4),
        ] {
            let counts = format!("{points} points, {indices} indices, {heights} heights");
            let (status, data) = shape_data(entity, points, indices, heights);
            assert_eq!(status, StatusCode::InvalidArgument, "{counts}");
            assert_eq!(
                peek_last_error(),
                "shape data counts differ from acacia_collider3d_get_shape"
            );
            assert_eq!(
                data,
                unwritten(points, indices, heights),
                "a refused copy writes nothing: {counts}"
            );
        }
        assert_eq!(
            shape_data(triangle, 3, 3, 0),
            (StatusCode::Ok, mesh(&TRIANGLE, &[0, 1, 2])),
            "the counts get_shape reports fit"
        );
        assert_eq!(
            shape_data(field, 0, 0, 4),
            (StatusCode::Ok, heights(&[0.0, 1.0, 2.0, 3.0])),
            "a heightfield copies its rows * cols heights"
        );
    })
    .expect("no world is bound");
}
