use std::ptr::{null, null_mut};

use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::error_buffer::peek_last_error;

use super::*;

fn point2d(x: f32, y: f32, mode: SplineTangentMode) -> FfiSplinePoint2D {
    FfiSplinePoint2D {
        position: Vector2::new(x, y),
        mode: mode as u8,
        ..FfiSplinePoint2D::default()
    }
}

fn point3d(position: Vector3, roll: f32) -> FfiSplinePoint3D {
    FfiSplinePoint3D {
        position,
        roll,
        ..FfiSplinePoint3D::default()
    }
}

/// An L of two straight sides, 3 then 4 long.
fn corner() -> [FfiSplinePoint2D; 3] {
    let linear = SplineTangentMode::Linear;
    [
        point2d(0.0, 0.0, linear),
        point2d(3.0, 0.0, linear),
        point2d(3.0, 4.0, linear),
    ]
}

fn sample2d(points: &[FfiSplinePoint2D], closed: bool, at: f32, by_distance: bool) -> (StatusCode, FfiSplineSample2D) {
    out_value(|out| {
        // SAFETY: `points` holds `points.len()` readable points and `out` is a live slot.
        unsafe {
            acacia_spline2d_sample(
                points.as_ptr(),
                points.len() as u32,
                u8::from(closed),
                at,
                u8::from(by_distance),
                out,
            )
        }
    })
}

fn sample3d(points: &[FfiSplinePoint3D], at: f32, by_distance: bool) -> (StatusCode, FfiSplineSample3D) {
    assert_eq!(
        core::mem::size_of::<FfiSplineSample3D>(),
        40,
        "the layout the managed side reads"
    );
    out_value(|out| {
        // SAFETY: `points` holds `points.len()` readable points and `out` is a live slot.
        unsafe { acacia_spline3d_sample(points.as_ptr(), points.len() as u32, 0, at, u8::from(by_distance), out) }
    })
}

fn split2d(points: &[FfiSplinePoint2D], fraction: f32, capacity: usize) -> (StatusCode, Vec<FfiSplinePoint2D>, u32) {
    let mut buffer = vec![FfiSplinePoint2D::default(); capacity];
    let mut count = 0;
    let pointer = if capacity == 0 { null_mut() } else { buffer.as_mut_ptr() };
    // SAFETY: `points` is readable and `pointer` addresses `capacity` writable slots when non-null.
    let status = unsafe {
        acacia_spline2d_split(
            points.as_ptr(),
            points.len() as u32,
            0,
            fraction,
            pointer,
            capacity as u32,
            Out::from(&mut count),
        )
    };
    buffer.truncate(count as usize);
    (status, buffer, count)
}

#[test]
fn a_2d_spline_samples_by_fraction_and_distance_and_measures_its_length() {
    let points = corner();
    let (status, sample) = sample2d(&points, false, 0.25, false);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(sample.position, Vector2::new(1.5, 0.0));
    assert_eq!(sample.tangent, Vector2::UNIT_X);
    assert_eq!(sample.rotation, 0.0);
    let (status, sample) = sample2d(&points, false, 5.0, true);
    assert_eq!(status, StatusCode::Ok);
    assert!(
        (sample.position - Vector2::new(3.0, 2.0)).length() < 1e-5,
        "{}",
        sample.position
    );
    assert!((sample.rotation - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
    let (status, closed) = sample2d(&points, true, 1.0, false);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(closed.position, Vector2::ZERO, "a closed spline wraps");

    let (status, length) = out_value(|out| {
        // SAFETY: `points` holds three readable points and `out` is a live slot.
        unsafe { acacia_spline2d_length(points.as_ptr(), 3, 1, out) }
    });
    assert_eq!(status, StatusCode::Ok);
    assert!((length - 12.0).abs() < 1e-5, "{length}");
    // SAFETY: a zero count never reads the null pointer.
    assert_eq!(unsafe { acacia_spline2d_validate(null(), 0) }, StatusCode::Ok);
    let (status, empty) = sample2d(&[], false, 0.5, false);
    assert_eq!((status, empty.position), (StatusCode::Ok, Vector2::ZERO));
}

#[test]
fn a_2d_spline_refuses_bad_points_and_arguments() {
    let mut bad = corner();
    bad[1].mode = 4;
    // SAFETY: `bad` holds three readable points.
    let status = unsafe { acacia_spline2d_validate(bad.as_ptr(), 3) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(peek_last_error().contains("invalid spline tangent mode"));
    bad[1].mode = 0;
    bad[2].in_tangent.y = f32::NAN;
    // SAFETY: `bad` holds three readable points.
    let status = unsafe { acacia_spline2d_validate(bad.as_ptr(), 3) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(peek_last_error().contains("must be finite"));
    // SAFETY: a nonzero count with a null pointer is refused before any read.
    let status = unsafe { acacia_spline2d_validate(null(), 2) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let points = corner();
    assert_eq!(
        sample2d(&points, false, f32::INFINITY, false).0,
        StatusCode::InvalidArgument
    );
    assert!(peek_last_error().contains("at must be finite"));
    // SAFETY: `points` is readable; the null output is refused before any write.
    let status = unsafe { acacia_spline2d_sample(points.as_ptr(), 3, 0, 0.5, 0, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    // SAFETY: `points` is readable; the null output is refused before any write.
    let status = unsafe { acacia_spline2d_length(points.as_ptr(), 3, 0, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn package_abis_read_2d_spline_points_through_the_shared_codec() {
    let point = SplinePoint2D {
        position: Vector2::new(1.0, 2.0),
        in_tangent: Vector2::new(-0.5, 0.0),
        out_tangent: Vector2::new(0.5, 0.25),
        mode: SplineTangentMode::Broken,
    };
    let wire = FfiSplinePoint2D::encode(&point);
    assert_eq!(wire.mode, 3);
    assert_eq!(wire.decode(), Ok(point));
    let points = corner();
    // SAFETY: `points` holds `points.len()` readable values.
    let spline = unsafe { read_spline2d(points.as_ptr(), points.len() as u32, 1) }.unwrap();
    assert!(spline.closed());
    assert_eq!(spline.points()[2].position, Vector2::new(3.0, 4.0));
    let unknown = [FfiSplinePoint2D { mode: 4, ..points[0] }];
    // SAFETY: `unknown` holds one readable value.
    let refused = unsafe { read_spline2d(unknown.as_ptr(), 1, 0) };
    assert_eq!(refused.err(), Some(StatusCode::InvalidArgument));
    assert_eq!(peek_last_error(), "invalid spline tangent mode");
}

#[test]
fn a_2d_spline_finds_its_closest_point_or_says_it_has_none() {
    let points = corner();
    let mut found = 9;
    let mut nearest = FfiSplineNearest2D::default();
    // SAFETY: `points` is readable and both outputs are live slots.
    let status = unsafe {
        acacia_spline2d_closest_point(
            points.as_ptr(),
            3,
            0,
            Vector2::new(1.0, 1.0),
            Out::from(&mut found),
            Out::from(&mut nearest),
        )
    };
    assert_eq!((status, found), (StatusCode::Ok, 1));
    assert!((nearest.position - Vector2::new(1.0, 0.0)).length() < 1e-5);
    assert!((nearest.distance - 1.0).abs() < 1e-5);
    assert!((nearest.fraction - 1.0 / 6.0).abs() < 1e-5);

    let untouched = FfiSplineNearest2D {
        fraction: 7.0,
        ..FfiSplineNearest2D::default()
    };
    let mut nearest = untouched;
    // SAFETY: one readable point and live output slots.
    let status = unsafe {
        acacia_spline2d_closest_point(
            points.as_ptr(),
            1,
            0,
            Vector2::ZERO,
            Out::from(&mut found),
            Out::from(&mut nearest),
        )
    };
    assert_eq!((status, found, nearest), (StatusCode::Ok, 0, untouched));
    // SAFETY: `points` is readable and both outputs are live slots.
    let status = unsafe {
        acacia_spline2d_closest_point(
            points.as_ptr(),
            3,
            0,
            Vector2::new(f32::NAN, 0.0),
            Out::from(&mut found),
            Out::from(&mut nearest),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn a_2d_split_asks_for_room_then_writes_the_inserted_points() {
    let points = corner();
    let (status, _, count) = split2d(&points, 0.25, 0);
    assert_eq!((status, count), (StatusCode::Ok, 4));
    let (status, split, count) = split2d(&points, 0.25, 4);
    assert_eq!((status, count), (StatusCode::Ok, 4));
    assert_eq!(split[1], point2d(1.5, 0.0, SplineTangentMode::Linear));
    assert_eq!(split[2], points[1]);
    let (status, _, _) = split2d(&points, 0.25, 3);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(peek_last_error().contains("InsufficientCapacity"));
    let (status, split, count) = split2d(&points[..1], 0.5, 4);
    assert_eq!((status, count, split.len()), (StatusCode::Ok, 0, 0));
    assert_eq!(split2d(&points, f32::NAN, 4).0, StatusCode::InvalidArgument);
}

#[test]
fn a_3d_spline_samples_rolls_and_splits() {
    let points = [
        point3d(Vector3::ZERO, 0.0),
        point3d(Vector3::new(10.0, 0.0, 0.0), core::f32::consts::FRAC_PI_2),
    ];
    let (status, sample) = sample3d(&points, 1.0, false);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(sample.position, Vector3::new(10.0, 0.0, 0.0));
    assert_eq!(sample.tangent, Vector3::UNIT_X);
    let rotation = acacia_core::Quaternion::new(
        sample.rotation.x,
        sample.rotation.y,
        sample.rotation.z,
        sample.rotation.w,
    );
    assert!(
        (Vector3::UNIT_Y.transform_by_quaternion(rotation) - Vector3::UNIT_Z).length() < 1e-6,
        "rolled up"
    );
    let (status, sample) = sample3d(&points, 4.0, true);
    assert_eq!(status, StatusCode::Ok);
    assert!((sample.position - Vector3::new(4.0, 0.0, 0.0)).length() < 1e-5);

    let (status, length) = out_value(|out| {
        // SAFETY: `points` holds two readable points and `out` is a live slot.
        unsafe { acacia_spline3d_length(points.as_ptr(), 2, 0, out) }
    });
    assert_eq!(status, StatusCode::Ok);
    assert!((length - 10.0).abs() < 1e-5);

    let mut found = 0;
    let mut nearest = FfiSplineNearest3D::default();
    // SAFETY: `points` is readable and both outputs are live slots.
    let status = unsafe {
        acacia_spline3d_closest_point(
            points.as_ptr(),
            2,
            0,
            Vector3::new(3.0, 2.0, 0.0),
            Out::from(&mut found),
            Out::from(&mut nearest),
        )
    };
    assert_eq!((status, found), (StatusCode::Ok, 1));
    assert!((nearest.position - Vector3::new(3.0, 0.0, 0.0)).length() < 1e-5);
    assert!((nearest.distance - 2.0).abs() < 1e-5);

    let mut split = [FfiSplinePoint3D::default(); 3];
    let mut count = 0;
    // SAFETY: `points` is readable and `split` holds three writable slots.
    let status =
        unsafe { acacia_spline3d_split(points.as_ptr(), 2, 0, 0.5, split.as_mut_ptr(), 3, Out::from(&mut count)) };
    assert_eq!((status, count), (StatusCode::Ok, 3));
    assert_eq!(split[1].position, Vector3::new(5.0, 0.0, 0.0));
    assert!((split[1].roll - core::f32::consts::FRAC_PI_4).abs() < 1e-6);

    let mut bad = points;
    bad[0].roll = f32::INFINITY;
    // SAFETY: `bad` holds two readable points.
    let status = unsafe { acacia_spline3d_validate(bad.as_ptr(), 2) };
    assert_eq!(status, StatusCode::InvalidArgument);
    bad[0].roll = 0.0;
    bad[0].mode = 9;
    // SAFETY: `bad` holds two readable points.
    let status = unsafe { acacia_spline3d_validate(bad.as_ptr(), 2) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(sample3d(&points, f32::NAN, true).0, StatusCode::InvalidArgument);
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn an_entity_spline_copies_out_after_a_count_query() {
    use acacia_scripting_core::ffi::access::write_world;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    acacia_spline::engine::install_splines(&mut world);
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut count = 0;
        let mut closed = 0;
        // SAFETY: a null buffer only asks for the count.
        let status =
            unsafe { acacia_spline2d_get(entity, null_mut(), 0, Out::from(&mut count), Out::from(&mut closed)) };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert!(peek_last_error().contains("entity has no Spline2D"));

        let points: Vec<SplinePoint2D> = corner().iter().map(|point| point.decode().unwrap()).collect();
        let spline = Spline2D::default().with_points(points).unwrap().with_closed(true);
        write_world(|world| world.add_component(Entity::from(entity), spline)).unwrap();
        // SAFETY: a null buffer only asks for the count.
        let status =
            unsafe { acacia_spline2d_get(entity, null_mut(), 0, Out::from(&mut count), Out::from(&mut closed)) };
        assert_eq!((status, count, closed), (StatusCode::Ok, 3, 1));
        let mut buffer = [FfiSplinePoint2D::default(); 3];
        // SAFETY: `buffer` holds three writable slots.
        let status = unsafe {
            acacia_spline2d_get(
                entity,
                buffer.as_mut_ptr(),
                3,
                Out::from(&mut count),
                Out::from(&mut closed),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(buffer, corner());
        // SAFETY: `buffer` holds two writable slots, fewer than the spline needs.
        let status = unsafe {
            acacia_spline2d_get(
                entity,
                buffer.as_mut_ptr(),
                2,
                Out::from(&mut count),
                Out::from(&mut closed),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        let points = vec![SplinePoint3D {
            position: Vector3::ONE,
            roll: 0.5,
            mode: SplineTangentMode::Auto,
            ..SplinePoint3D::default()
        }];
        write_world(|world| {
            world.add_component(Entity::from(entity), Spline3D::default().with_points(points).unwrap())
        })
        .unwrap();
        let mut buffer = [FfiSplinePoint3D::default(); 1];
        // SAFETY: `buffer` holds one writable slot.
        let status = unsafe {
            acacia_spline3d_get(
                entity,
                buffer.as_mut_ptr(),
                1,
                Out::from(&mut count),
                Out::from(&mut closed),
            )
        };
        assert_eq!((status, count, closed), (StatusCode::Ok, 1, 0));
        assert_eq!(buffer[0].roll, 0.5);
        assert_eq!(buffer[0].mode, SplineTangentMode::Auto as u8);
        // SAFETY: the null output is refused before any read.
        let status = unsafe { acacia_spline3d_get(entity, null_mut(), 0, Out::null(), Out::from(&mut closed)) };
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn the_spline_domain_table_registers_every_export() {
    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = acacia_scripting_core::unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the spline C ABI sources are readable");
    assert!(unregistered.is_empty(), "unregistered spline exports: {unregistered:?}");
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "spline");
    assert_eq!(DOMAIN_FFI_EXPORTS.names().count(), 12);
}
