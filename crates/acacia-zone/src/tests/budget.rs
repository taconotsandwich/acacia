use acacia_core::engine::ToGlam;
use std::hint::black_box;

use acacia_benchmark_support::allocations_during;
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use glam::{Vec2, Vec3};

use crate as zone_api;
use crate::engine::{evaluate_zones_2d, evaluate_zones_3d, prepare_zones};
use crate::{
    Zone2D, Zone3D, ZoneGeometry2D, ZoneGeometry3D, ZoneLayerMask, ZoneOverride, ZoneOverrideRegistry, ZoneQueryBuffer,
};
use acacia_core::SettingBlock;

#[allow(dead_code, reason = "benchmark functions share the untimed correctness fixtures")]
#[path = "../../benches/support/zone.rs"]
mod workload;

use workload::{
    AudioSend, DirtyProfileRig, DirtyZoneRig2D, DirtyZoneRig3D, POINTS_2D, POINTS_3D, RenderAtmosphere, RenderBloom,
    RenderCloudCoverage, RenderColorGrading, RenderContactShadow, RenderDepthOfField, RenderExposure, RenderMotionBlur,
    RenderTonemap, SPARSE_ZONES, ZONES, audio_base, base, complex_shapes_world_2d, complex_shapes_world_3d,
    crowded_multi_type_world_2d, crowded_multi_type_world_3d, crowded_world, crowded_world_2d, sparse_world_2d,
    sparse_world_3d,
};

#[test]
fn every_zone_in_the_budget_world_reaches_the_query_point() {
    let world = crowded_world();
    let mut reached = 0;
    world.query_each::<(&Zone3D, Option<&WorldTransform3D>), acacia_ecs::Active, ()>(|(zone, transform)| {
        let t = transform.copied().unwrap_or_default();
        let geometry = ZoneGeometry3D::prepare(
            &zone.shape,
            t.position().to_glam(),
            t.rotation().to_glam(),
            t.scale().to_glam(),
        )
        .unwrap();
        let distance = geometry.project(Vec3::new(1.75, 0.5, 0.0)).distance;
        if crate::query::falloff(zone.weight, zone.blend_distance, zone.falloff(), distance) > 0.0 {
            reached += 1;
        }
    });
    assert_eq!(reached, ZONES);
}

#[test]
fn every_zone_in_the_2d_budget_world_reaches_the_query_point() {
    let world = crowded_world_2d();
    let mut reached = 0;
    world.query_each::<(&Zone2D, Option<&WorldTransform2D>), acacia_ecs::Active, ()>(|(zone, transform)| {
        let t = transform.copied().unwrap_or_default();
        let geometry =
            ZoneGeometry2D::prepare(&zone.shape, t.position().to_glam(), t.rotation(), t.scale().to_glam()).unwrap();
        let distance = geometry.project(Vec2::new(1.75, 0.5)).distance;
        if crate::query::falloff(zone.weight, zone.blend_distance, zone.falloff(), distance) > 0.0 {
            reached += 1;
        }
    });
    assert_eq!(reached, ZONES);
}

#[test]
fn sparse_4096_3d_matches_equivalence_layer_masks_and_low_overlap() {
    let (world, b) = sparse_world_3d();
    let mut active_zones = 0_usize;
    let mut aabb_passes_by_point = [0_usize; 8];
    world.query_each::<&Zone3D, acacia_ecs::Active, ()>(|_| active_zones += 1);
    assert_eq!(active_zones, SPARSE_ZONES);

    world.query_each::<(&Zone3D, Option<&WorldTransform3D>), acacia_ecs::Active, ()>(|(zone, transform)| {
        let t = transform.copied().unwrap_or_default();
        let geometry = ZoneGeometry3D::prepare(
            &zone.shape,
            t.position().to_glam(),
            t.rotation().to_glam(),
            t.scale().to_glam(),
        )
        .unwrap();
        let pad = zone.blend_distance.max(0.0);
        let bounds = geometry.bounds();
        for (idx, &point) in POINTS_3D.iter().enumerate() {
            let inside = match bounds {
                None => true,
                Some(aabb) => {
                    point.x >= aabb.min.x - pad
                        && point.x <= aabb.max.x + pad
                        && point.y >= aabb.min.y - pad
                        && point.y <= aabb.max.y + pad
                        && point.z >= aabb.min.z - pad
                        && point.z <= aabb.max.z + pad
                }
            };
            if inside {
                aabb_passes_by_point[idx] += 1;
            }
        }
    });

    let snap = crate::engine::snapshot_3d(&world);
    let mut buf = ZoneQueryBuffer::new(32).unwrap();
    for (idx, &point) in POINTS_3D.iter().enumerate() {
        let direct = evaluate_zones_3d(&world, point, ZoneLayerMask::ALL, &b.fog, base()).unwrap();
        let q = snap.query(point, ZoneLayerMask::ALL).unwrap();
        let q_buf = snap.query_into(point, ZoneLayerMask::ALL, &mut buf).unwrap();
        assert_eq!(q.resolve(&b.fog, base(), None).unwrap(), direct);
        assert_eq!(q_buf.resolve(&b.fog, base(), None).unwrap(), direct);
        let hits = q_buf.contributions(&b.fog, None).unwrap();
        assert!(aabb_passes_by_point[idx] <= 5, "unexpected AABB flood at p{idx}");
        assert!(
            (1..=5).contains(&hits.len()),
            "unexpected 3D sparse hit count {}",
            hits.len()
        );
    }

    let far = snap
        .query_into(Vec3::splat(-50.0), ZoneLayerMask::ALL, &mut buf)
        .unwrap();
    assert_eq!(far.contributions(&b.fog, None).unwrap().len(), 1);
    let masked = snap.query_into(POINTS_3D[3], ZoneLayerMask::DEFAULT, &mut buf).unwrap();
    assert_eq!(
        masked.resolve(&b.fog, base(), None).unwrap(),
        evaluate_zones_3d(&world, POINTS_3D[3], ZoneLayerMask::DEFAULT, &b.fog, base()).unwrap(),
    );
}

#[test]
fn sparse_4096_2d_matches_equivalence_layer_masks_and_low_overlap() {
    let (world, b) = sparse_world_2d();
    let mut active_zones = 0_usize;
    let mut aabb_passes_by_point = [0_usize; 8];
    world.query_each::<&Zone2D, acacia_ecs::Active, ()>(|_| active_zones += 1);
    assert_eq!(active_zones, SPARSE_ZONES);

    world.query_each::<(&Zone2D, Option<&WorldTransform2D>), acacia_ecs::Active, ()>(|(zone, transform)| {
        let t = transform.copied().unwrap_or_default();
        let geometry =
            ZoneGeometry2D::prepare(&zone.shape, t.position().to_glam(), t.rotation(), t.scale().to_glam()).unwrap();
        let pad = zone.blend_distance.max(0.0);
        let bounds = geometry.bounds();
        for (idx, &point) in POINTS_2D.iter().enumerate() {
            let inside = match bounds {
                None => true,
                Some(aabb) => {
                    point.x >= aabb.min.x - pad
                        && point.x <= aabb.max.x + pad
                        && point.y >= aabb.min.y - pad
                        && point.y <= aabb.max.y + pad
                }
            };
            if inside {
                aabb_passes_by_point[idx] += 1;
            }
        }
    });

    let snap = crate::engine::snapshot_2d(&world);
    let mut buf = ZoneQueryBuffer::new(32).unwrap();
    for (idx, &point) in POINTS_2D.iter().enumerate() {
        let direct = evaluate_zones_2d(&world, point, ZoneLayerMask::ALL, &b.fog, base()).unwrap();
        let q = snap.query(point, ZoneLayerMask::ALL).unwrap();
        let q_buf = snap.query_into(point, ZoneLayerMask::ALL, &mut buf).unwrap();
        assert_eq!(q.resolve(&b.fog, base(), None).unwrap(), direct);
        assert_eq!(q_buf.resolve(&b.fog, base(), None).unwrap(), direct);
        let hits = q_buf.contributions(&b.fog, None).unwrap();
        assert!(aabb_passes_by_point[idx] <= 5, "unexpected 2D AABB flood at p{idx}");
        assert!(
            (1..=5).contains(&hits.len()),
            "unexpected 2D sparse hit count {}",
            hits.len()
        );
    }

    let far = snap
        .query_into(Vec2::splat(-50.0), ZoneLayerMask::ALL, &mut buf)
        .unwrap();
    assert_eq!(far.contributions(&b.fog, None).unwrap().len(), 1);
    let masked = snap.query_into(POINTS_2D[3], ZoneLayerMask::DEFAULT, &mut buf).unwrap();
    assert_eq!(
        masked.resolve(&b.fog, base(), None).unwrap(),
        evaluate_zones_2d(&world, POINTS_2D[3], ZoneLayerMask::DEFAULT, &b.fog, base()).unwrap(),
    );
}

#[test]
fn complex_shapes_and_shared_multi_type_queries_are_consistent() {
    let (complex_3d, cb3) = complex_shapes_world_3d();
    let snap_c3 = crate::engine::snapshot_3d(&complex_3d);
    let (complex_2d, cb2) = complex_shapes_world_2d();
    let snap_c2 = crate::engine::snapshot_2d(&complex_2d);
    let mut buf = ZoneQueryBuffer::new(ZONES).unwrap();

    for point in POINTS_3D {
        let q = snap_c3.query_into(point, ZoneLayerMask::ALL, &mut buf).unwrap();
        let direct = evaluate_zones_3d(&complex_3d, point, ZoneLayerMask::ALL, &cb3.fog, base()).unwrap();
        assert_eq!(q.resolve(&cb3.fog, base(), None).unwrap(), direct);
        assert!(direct.density.value.is_finite());
    }
    for point in POINTS_2D {
        let q = snap_c2.query_into(point, ZoneLayerMask::ALL, &mut buf).unwrap();
        let direct = evaluate_zones_2d(&complex_2d, point, ZoneLayerMask::ALL, &cb2.fog, base()).unwrap();
        assert_eq!(q.resolve(&cb2.fog, base(), None).unwrap(), direct);
        assert!(direct.density.value.is_finite());
    }

    let (multi_3d, b3) = crowded_multi_type_world_3d();
    let snap_m3 = crate::engine::snapshot_3d(&multi_3d);
    let q3 = snap_m3.query_into(POINTS_3D[2], ZoneLayerMask::ALL, &mut buf).unwrap();
    assert_eq!(
        q3.resolve(&b3.bloom, RenderBloom::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.bloom,
            RenderBloom::default()
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.color_grading, RenderColorGrading::default(), None)
            .unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.color_grading,
            RenderColorGrading::default(),
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.tonemap, RenderTonemap::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.tonemap,
            RenderTonemap::default()
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.dof, RenderDepthOfField::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.dof,
            RenderDepthOfField::default()
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.motion_blur, RenderMotionBlur::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.motion_blur,
            RenderMotionBlur::default(),
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.contact_shadow, RenderContactShadow::default(), None)
            .unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.contact_shadow,
            RenderContactShadow::default(),
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.exposure, RenderExposure::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.exposure,
            RenderExposure::default()
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.atmosphere, RenderAtmosphere::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.atmosphere,
            RenderAtmosphere::default(),
        )
        .unwrap(),
    );
    assert_eq!(
        q3.resolve(&b3.clouds, RenderCloudCoverage::default(), None).unwrap(),
        evaluate_zones_3d(
            &multi_3d,
            POINTS_3D[2],
            ZoneLayerMask::ALL,
            &b3.clouds,
            RenderCloudCoverage::default(),
        )
        .unwrap(),
    );
    let pred = |send: &AudioSend| (send.listener_mask.value & 1) != 0;
    let audio_contribs = q3.contributions(&b3.audio, Some(&pred)).unwrap();
    assert!(!audio_contribs.is_empty());
    assert!(audio_contribs.iter().all(|c| (c.value.listener_mask.value & 1) != 0));
    assert_eq!(
        q3.resolve(&b3.audio, audio_base(), None).unwrap(),
        evaluate_zones_3d(&multi_3d, POINTS_3D[2], ZoneLayerMask::ALL, &b3.audio, audio_base()).unwrap(),
    );

    let (multi_2d, b2) = crowded_multi_type_world_2d();
    let snap_m2 = crate::engine::snapshot_2d(&multi_2d);
    let q2 = snap_m2.query_into(POINTS_2D[2], ZoneLayerMask::ALL, &mut buf).unwrap();
    assert_eq!(
        q2.resolve(&b2.bloom, RenderBloom::default(), None).unwrap(),
        evaluate_zones_2d(
            &multi_2d,
            POINTS_2D[2],
            ZoneLayerMask::ALL,
            &b2.bloom,
            RenderBloom::default()
        )
        .unwrap(),
    );
    let audio_contribs_2d = q2.contributions(&b2.audio, Some(&pred)).unwrap();
    assert!(!audio_contribs_2d.is_empty());
    assert!(audio_contribs_2d.iter().all(|c| (c.value.listener_mask.value & 1) != 0));
}

#[test]
fn dirty_zone_and_dirty_profile_rigs_rebuild_snapshots() {
    let mut rig_3d = DirtyZoneRig3D::new(true);
    let edge_3d = Vec3::new(-0.50, 0.5, 0.0);
    let fog_rig_3d = workload::binding::<workload::Fog>(&rig_3d.world);
    let before_zone_3d = evaluate_zones_3d(&rig_3d.world, edge_3d, ZoneLayerMask::ALL, &fog_rig_3d, base()).unwrap();
    rig_3d.dirty_next();
    prepare_zones(&mut rig_3d.world);
    let after_zone_3d = evaluate_zones_3d(&rig_3d.world, edge_3d, ZoneLayerMask::ALL, &fog_rig_3d, base()).unwrap();
    assert_ne!(before_zone_3d, after_zone_3d);

    let mut rig_2d = DirtyZoneRig2D::new(true);
    let edge_2d = Vec2::new(-0.50, 0.5);
    let fog_rig_2d = workload::binding::<workload::Fog>(&rig_2d.world);
    let before_zone_2d = evaluate_zones_2d(&rig_2d.world, edge_2d, ZoneLayerMask::ALL, &fog_rig_2d, base()).unwrap();
    rig_2d.dirty_next();
    prepare_zones(&mut rig_2d.world);
    let after_zone_2d = evaluate_zones_2d(&rig_2d.world, edge_2d, ZoneLayerMask::ALL, &fog_rig_2d, base()).unwrap();
    assert_ne!(before_zone_2d, after_zone_2d);

    let mut prof_3d = DirtyProfileRig::new_3d();
    let fog_b3 = workload::binding::<workload::Fog>(&prof_3d.world);
    let before_3d = evaluate_zones_3d(&prof_3d.world, POINTS_3D[0], ZoneLayerMask::ALL, &fog_b3, base()).unwrap();
    prof_3d.dirty_next();
    prepare_zones(&mut prof_3d.world);
    let after_3d = evaluate_zones_3d(&prof_3d.world, POINTS_3D[0], ZoneLayerMask::ALL, &fog_b3, base()).unwrap();
    assert_ne!(before_3d, after_3d);

    let mut prof_2d = DirtyProfileRig::new_2d();
    let fog_b2 = workload::binding::<workload::Fog>(&prof_2d.world);
    let before_2d = evaluate_zones_2d(&prof_2d.world, POINTS_2D[0], ZoneLayerMask::ALL, &fog_b2, base()).unwrap();
    prof_2d.dirty_next();
    prepare_zones(&mut prof_2d.world);
    let after_2d = evaluate_zones_2d(&prof_2d.world, POINTS_2D[0], ZoneLayerMask::ALL, &fog_b2, base()).unwrap();
    assert_ne!(before_2d, after_2d);
}

#[test]
fn reused_query_buffer_performs_zero_heap_allocations() {
    let (_canary, canary_allocs) = allocations_during(|| black_box(Box::new([1_u64; 64])));
    assert!(canary_allocs > 0, "counting allocator canary did not record allocation");

    let (multi_3d, _b3) = crowded_multi_type_world_3d();
    let snap_m3 = crate::engine::snapshot_3d(&multi_3d);
    let (multi_2d, _b2) = crowded_multi_type_world_2d();
    let snap_m2 = crate::engine::snapshot_2d(&multi_2d);
    let (sparse_3d, _sb3) = sparse_world_3d();
    let snap_s3 = crate::engine::snapshot_3d(&sparse_3d);
    let (sparse_2d, _sb2) = sparse_world_2d();
    let snap_s2 = crate::engine::snapshot_2d(&sparse_2d);
    let (complex_3d, _cb3) = complex_shapes_world_3d();
    let snap_c3 = crate::engine::snapshot_3d(&complex_3d);
    let (complex_2d, _cb2) = complex_shapes_world_2d();
    let snap_c2 = crate::engine::snapshot_2d(&complex_2d);

    let mut buf_256 = ZoneQueryBuffer::new(ZONES).unwrap();
    let _ = snap_m3
        .query_into(POINTS_3D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    let _ = snap_m2
        .query_into(POINTS_2D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    let _ = snap_c3
        .query_into(POINTS_3D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    let _ = snap_c2
        .query_into(POINTS_2D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    let mut buf_sparse = ZoneQueryBuffer::new(32).unwrap();
    let _ = snap_s3
        .query_into(POINTS_3D[0], ZoneLayerMask::ALL, &mut buf_sparse)
        .unwrap();
    let _ = snap_s2
        .query_into(POINTS_2D[0], ZoneLayerMask::ALL, &mut buf_sparse)
        .unwrap();

    let ((), crowded_3d_allocs) = allocations_during(|| {
        for point in POINTS_3D {
            black_box(
                snap_m3
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap(),
            );
        }
    });
    assert_eq!(crowded_3d_allocs, 0);

    let ((), crowded_2d_allocs) = allocations_during(|| {
        for point in POINTS_2D {
            black_box(
                snap_m2
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap(),
            );
        }
    });
    assert_eq!(crowded_2d_allocs, 0);

    let ((), complex_3d_allocs) = allocations_during(|| {
        for point in POINTS_3D {
            black_box(
                snap_c3
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap(),
            );
        }
    });
    assert_eq!(complex_3d_allocs, 0);

    let ((), complex_2d_allocs) = allocations_during(|| {
        for point in POINTS_2D {
            black_box(
                snap_c2
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap(),
            );
        }
    });
    assert_eq!(complex_2d_allocs, 0);

    let ((), sparse_3d_allocs) = allocations_during(|| {
        for point in POINTS_3D {
            black_box(
                snap_s3
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap(),
            );
        }
    });
    assert_eq!(sparse_3d_allocs, 0);

    let ((), sparse_2d_allocs) = allocations_during(|| {
        for point in POINTS_2D {
            black_box(
                snap_s2
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap(),
            );
        }
    });
    assert_eq!(sparse_2d_allocs, 0);
}

#[test]
fn ordered_and_normalized_resolve_allocations_are_bounded() {
    let (multi_3d, b3) = crowded_multi_type_world_3d();
    let snap_m3 = crate::engine::snapshot_3d(&multi_3d);
    let (multi_2d, b2) = crowded_multi_type_world_2d();
    let snap_m2 = crate::engine::snapshot_2d(&multi_2d);

    let mut buf_256 = ZoneQueryBuffer::new(ZONES).unwrap();
    let _ = snap_m3
        .query_into(POINTS_3D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    let _ = snap_m2
        .query_into(POINTS_2D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();

    // Warm OnceLock schema caches before counting resolve-path allocations.
    let q_warm_3d = snap_m3
        .query_into(POINTS_3D[0], ZoneLayerMask::ALL, &mut buf_256)
        .unwrap();
    black_box(q_warm_3d.resolve(&b3.fog, base(), None).unwrap());
    black_box(q_warm_3d.resolve(&b3.audio, audio_base(), None).unwrap());

    let ((), fog_3d_allocs) = allocations_during(|| {
        for point in POINTS_3D {
            let q = snap_m3
                .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                .unwrap();
            black_box(q.resolve(&b3.fog, base(), None).unwrap());
        }
    });
    assert!(
        fog_3d_allocs <= 8,
        "expected <= 1 allocation per 256-zone 3D resolve, observed {fog_3d_allocs}"
    );

    let ((), fog_2d_allocs) = allocations_during(|| {
        for point in POINTS_2D {
            let q = snap_m2
                .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                .unwrap();
            black_box(q.resolve(&b2.fog, base(), None).unwrap());
        }
    });
    assert!(
        fog_2d_allocs <= 8,
        "expected <= 1 allocation per 256-zone 2D resolve, observed {fog_2d_allocs}"
    );

    let ((), audio_3d_allocs) = allocations_during(|| {
        for point in POINTS_3D {
            let q = snap_m3
                .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                .unwrap();
            black_box(q.resolve(&b3.audio, audio_base(), None).unwrap());
        }
    });
    assert!(
        audio_3d_allocs <= 64,
        "expected bounded Normalized resolve allocations, observed {audio_3d_allocs}"
    );

    let dyn_fog = multi_3d
        .resource::<ZoneOverrideRegistry>()
        .bind(&workload::Fog::schema().type_name)
        .unwrap();
    let dyn_bases: Vec<_> = (0..POINTS_3D.len())
        .map(|_| SettingBlock::try_from(&dyn_fog).unwrap())
        .collect();
    let ((), dyn_3d_allocs) = allocations_during(|| {
        for (point, dyn_base) in POINTS_3D.into_iter().zip(dyn_bases) {
            let q = snap_m3
                .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                .unwrap();
            black_box(q.resolve(&dyn_fog, dyn_base, None).unwrap());
        }
    });
    assert!(
        dyn_3d_allocs <= 8,
        "expected <= 1 allocation per dynamic resolve, observed {dyn_3d_allocs}"
    );
}
