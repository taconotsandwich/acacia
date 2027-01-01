use acacia_core::Color;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gizmos::{
    GizmoCommandEncoder, GizmoConfig, GizmoConfigStore, GizmoDepthMode, GizmoGroup, GizmoPrimitiveBatch, Gizmos2D,
    Gizmos3D,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::{Vec2, Vec3};

use super::*;

mod renderer;

#[test]
fn submit_batch_decodes_2d_and_3d_streams_into_world() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let mut enc3 = GizmoCommandEncoder::new(false);
        enc3.line_3d(Vec3::ZERO, Vec3::X, Color::RED);
        let b3 = enc3.as_bytes();
        // SAFETY: `b3` is a valid Rust slice.
        let s3 = unsafe { acacia_gizmos3d_submit_batch(b3.as_ptr(), b3.len()) };
        assert_eq!(s3, StatusCode::Ok);

        let mut enc2 = GizmoCommandEncoder::new(true);
        enc2.circle_2d(Vec2::ZERO, 2.0, false, Color::GREEN);
        let b2 = enc2.as_bytes();
        // SAFETY: `b2` is a valid Rust slice.
        let s2 = unsafe { acacia_gizmos2d_submit_batch(b2.as_ptr(), b2.len()) };
        assert_eq!(s2, StatusCode::Ok);

        scope.with_mut(|world| {
            let cfg = GizmoConfigStore::new();
            let mut batch3 = GizmoPrimitiveBatch::default();
            acacia_gizmos::engine::collect_gizmos_3d(&world.resource::<Gizmos3D>(), &cfg, &mut batch3);
            assert_eq!(batch3.segments.len(), 1);
            let mut batch2 = GizmoPrimitiveBatch::default();
            acacia_gizmos::engine::collect_gizmos_2d(&world.resource::<Gizmos2D>(), &cfg, &mut batch2);
            assert!(batch2.segments.len() >= 16);
        });

        assert_eq!(acacia_gizmos2d_clear(), StatusCode::Ok);
        scope.with_mut(|world| {
            let cfg = GizmoConfigStore::new();
            let mut batch2 = GizmoPrimitiveBatch::default();
            acacia_gizmos::engine::collect_gizmos_2d(&world.resource::<Gizmos2D>(), &cfg, &mut batch2);
            assert!(batch2.is_empty());
            let mut batch3 = GizmoPrimitiveBatch::default();
            acacia_gizmos::engine::collect_gizmos_3d(&world.resource::<Gizmos3D>(), &cfg, &mut batch3);
            assert_eq!(batch3.segments.len(), 1);
        });

        assert_eq!(acacia_gizmos3d_clear(), StatusCode::Ok);
        scope.with_mut(|world| {
            let cfg = GizmoConfigStore::new();
            let mut batch3 = GizmoPrimitiveBatch::default();
            acacia_gizmos::engine::collect_gizmos_3d(&world.resource::<Gizmos3D>(), &cfg, &mut batch3);
            assert!(batch3.is_empty());
        });
    })
    .expect("world scope");
}

#[test]
fn config_and_clear_exports_roundtrip_and_validate() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_gizmos_set_enabled(0), StatusCode::Ok);
        let mut enabled = 1u8;
        assert_eq!(acacia_gizmos_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(enabled, 0);

        assert_eq!(
            acacia_gizmos_set_group_enabled(GizmoGroup::PHYSICS.0, 0),
            StatusCode::Ok
        );
        let mut group_enabled = 1u8;
        assert_eq!(
            acacia_gizmos_get_group_enabled(GizmoGroup::PHYSICS.0, Out::from(&mut group_enabled)),
            StatusCode::Ok
        );
        assert_eq!(group_enabled, 0);

        assert_eq!(
            acacia_gizmos_set_group_style(GizmoGroup::NAVIGATION.0, 2.0, 0.5, 1, 0.25),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_gizmos_set_group_style(GizmoGroup::NAVIGATION.0, -1.0, 0.5, -1, 0.25),
            StatusCode::InvalidArgument
        );

        scope.with_mut(|world| {
            let cfg = world.resource::<GizmoConfig>();
            let nav = GizmoConfigStore::of(&cfg).group(GizmoGroup::NAVIGATION);
            assert_eq!(nav.line_width_scale, 2.0);
            assert_eq!(nav.depth_override, Some(GizmoDepthMode::Occluded(0.25)));
        });

        assert_eq!(acacia_gizmos_clear(), StatusCode::Ok);
    })
    .expect("world scope");
}

#[test]
fn submit_batch_rejects_malformed_bytes_and_missing_world() {
    let garbage = [0xDEu8, 0xAD, 0xBE, 0xEF];
    // SAFETY: `garbage` is valid slice.
    let no_world_status = unsafe { acacia_gizmos3d_submit_batch(garbage.as_ptr(), garbage.len()) };
    assert_eq!(no_world_status, StatusCode::InternalError);

    let mut world = World::new();
    enter_world(&mut world, |_| {
        // SAFETY: `garbage` is valid slice.
        let status = unsafe { acacia_gizmos3d_submit_batch(garbage.as_ptr(), garbage.len()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("world scope");
}

#[test]
fn raw_depth_overrides_decode_or_name_what_is_wrong() {
    assert_eq!(depth_override_from_raw(-1, f32::NAN), Ok(None));
    assert_eq!(depth_override_from_raw(0, 0.0), Ok(Some(GizmoDepthMode::DepthTested)));
    assert_eq!(
        depth_override_from_raw(1, 0.25),
        Ok(Some(GizmoDepthMode::Occluded(0.25)))
    );
    assert_eq!(depth_override_from_raw(2, 0.0), Ok(Some(GizmoDepthMode::Overlay)));
    for tag in [-2, 3, 256] {
        assert_eq!(
            depth_override_from_raw(tag, 0.5),
            Err("gizmo depth_override must be -1 or 0..=2"),
            "{tag}"
        );
    }
    for alpha in [-0.5, 4.0, f32::NAN] {
        assert_eq!(
            depth_override_from_raw(1, alpha),
            Err("gizmo occluded_alpha must be in 0..=1"),
            "{alpha}"
        );
    }
}
