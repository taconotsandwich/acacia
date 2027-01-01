#[cfg(feature = "dimension-2d")]
#[test]
fn geometry2d_handles_are_generation_checked_and_world_scoped() {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiZoneBounds2D, FfiZoneProjection2D, FfiZoneShape2D, StatusCode};
    use glam::Vec2;

    let mut world_a = World::new();
    let mut handle_a = 0_u64;
    enter_world(&mut world_a, |_| {
        let poly = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        // SAFETY: `poly` is valid for 6 Vec2 reads.
        let status = unsafe {
            acacia_zone_geometry2d_prepare(
                FfiZoneShape2D::POLYGON,
                Vec2::ZERO,
                0.0,
                0.0,
                poly.as_ptr(),
                poly.len() as u32,
                Vec2::new(10.0, 0.0),
                0.0,
                Vec2::ONE,
                Out::from(&mut handle_a),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle_a, 0);

        let mut proj = FfiZoneProjection2D {
            point: Vector2::ZERO,
            distance: 0.0,
            inside: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
        assert_eq!(
            acacia_zone_geometry2d_project(handle_a, Vec2::new(11.5, 1.5), Out::from(&mut proj)),
            StatusCode::Ok
        );
        assert_eq!(proj.inside, 0);
        assert!((proj.distance - 0.5).abs() < 1e-4);

        let mut has_bounds = 0_u8;
        let mut bounds = FfiZoneBounds2D {
            min: Vector2::ZERO,
            max: Vector2::ZERO,
        };
        assert_eq!(
            acacia_zone_geometry2d_bounds(handle_a, Out::from(&mut has_bounds), Out::from(&mut bounds)),
            StatusCode::Ok
        );
        assert_eq!(has_bounds, 1);
        assert_eq!(bounds.min, Vector2::new(10.0, 0.0));
        assert_eq!(bounds.max, Vector2::new(12.0, 2.0));

        // Non-finite projection point rejected.
        assert_eq!(
            acacia_zone_geometry2d_project(handle_a, Vec2::new(f32::NAN, 0.0), Out::from(&mut proj)),
            StatusCode::InvalidArgument
        );
    });

    // World B cannot access or release World A's handle.
    let mut world_b = World::new();
    enter_world(&mut world_b, |_| {
        let mut proj = FfiZoneProjection2D {
            point: Vector2::ZERO,
            distance: 0.0,
            inside: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
        assert_eq!(
            acacia_zone_geometry2d_project(handle_a, Vec2::ZERO, Out::from(&mut proj)),
            StatusCode::InvalidHandle
        );
        assert_eq!(acacia_zone_geometry2d_release(handle_a), StatusCode::InvalidHandle);
    });

    // Release once succeeds in World A; second release fails as stale.
    enter_world(&mut world_a, |_| {
        assert_eq!(acacia_zone_geometry2d_release(handle_a), StatusCode::Ok);
        assert_eq!(acacia_zone_geometry2d_release(handle_a), StatusCode::InvalidHandle);
    });
}

#[cfg(feature = "dimension-3d")]
#[test]
fn geometry3d_handles_project_bounds_and_reject_stale_or_invalid_inputs() {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiQuat, FfiZoneBounds3D, FfiZoneProjection3D, FfiZoneShape3D, StatusCode};
    use glam::Vec3;

    let mut world = World::new();
    enter_world(&mut world, |_| {
        // Invalid rotation rejected before handle allocation.
        let mut bad_handle = 0_u64;
        // SAFETY: zero points pointer with point_count == 0.
        let bad = unsafe {
            acacia_zone_geometry3d_prepare(
                FfiZoneShape3D::SPHERE,
                Vec3::ZERO,
                1.0,
                0.0,
                std::ptr::null(),
                0,
                Vec3::ZERO,
                FfiQuat {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    w: 0.0,
                },
                Vec3::ONE,
                Out::from(&mut bad_handle),
            )
        };
        assert_eq!(bad, StatusCode::InvalidArgument);
        assert_eq!(bad_handle, 0);

        // Global geometry succeeds even with NaN transform and reports no bounds.
        let mut global_handle = 0_u64;
        let status = {
            // SAFETY: zero points pointer with point_count == 0.
            unsafe {
                acacia_zone_geometry3d_prepare(
                    FfiZoneShape3D::GLOBAL,
                    Vec3::ZERO,
                    0.0,
                    0.0,
                    std::ptr::null(),
                    0,
                    Vec3::splat(f32::NAN),
                    FfiQuat {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 1.0,
                    },
                    Vec3::ZERO,
                    Out::from(&mut global_handle),
                )
            }
        };
        assert_eq!(status, StatusCode::Ok);
        let mut has_bounds = 1_u8;
        let mut bounds = FfiZoneBounds3D {
            min: Vector3::ONE,
            max: Vector3::ONE,
        };
        assert_eq!(
            acacia_zone_geometry3d_bounds(global_handle, Out::from(&mut has_bounds), Out::from(&mut bounds)),
            StatusCode::Ok
        );
        assert_eq!(has_bounds, 0);

        let mut proj = FfiZoneProjection3D {
            point: Vector3::ZERO,
            distance: 1.0,
            inside: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
        assert_eq!(
            acacia_zone_geometry3d_project(global_handle, Vec3::new(1.0, 2.0, 3.0), Out::from(&mut proj)),
            StatusCode::Ok
        );
        assert_eq!(proj.inside, 1);
        assert_eq!(proj.distance, 0.0);
        assert_eq!(acacia_zone_geometry3d_release(global_handle), StatusCode::Ok);
        assert_eq!(
            acacia_zone_geometry3d_bounds(global_handle, Out::from(&mut has_bounds), Out::from(&mut bounds)),
            StatusCode::InvalidHandle
        );
    });
}
