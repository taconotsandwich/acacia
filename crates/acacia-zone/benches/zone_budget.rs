use std::cell::RefCell;
use std::hint::black_box;

use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_zone::engine::{evaluate_zones_2d, evaluate_zones_3d, prepare_zones};
use acacia_zone::{self as zone_api, ZoneLayerMask, ZoneQueryBuffer};
use criterion::{BatchSize, Criterion};

#[path = "support/zone.rs"]
mod workload;

use workload::{
    DirtyProfileRig, DirtyZoneRig2D, DirtyZoneRig3D, Fog, POINTS_2D, POINTS_3D, audio_base, base, binding,
    complex_shapes_world_2d, complex_shapes_world_3d, crowded_multi_type_world_2d, crowded_multi_type_world_3d,
    crowded_world, crowded_world_2d, eval_audio_listener_block_2d, eval_audio_listener_block_3d, eval_multi_output_2d,
    eval_multi_output_3d, resolve_all_render_2d, resolve_all_render_3d, sparse_world_2d, sparse_world_3d,
};

fn run(criterion: &mut Criterion<Instructions>) {
    eprintln!(
        "zone evaluation realtime budget: {:?} per point",
        workload::REALTIME_BUDGET
    );
    let mut group = criterion.benchmark_group("zone");

    // Retained 256-zone crowded workloads (8 points per iteration; divide by 8 for per-point).
    let mut world_256_3d = crowded_world();
    prepare_zones(&mut world_256_3d);
    let fog_3d = binding::<Fog>(&world_256_3d);
    criterion_case!(group, "zone.evaluate-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                black_box(
                    evaluate_zones_3d(&world_256_3d, black_box(point), ZoneLayerMask::ALL, &fog_3d, base()).unwrap(),
                );
            }
        });
    });

    let mut world_256_2d = crowded_world_2d();
    prepare_zones(&mut world_256_2d);
    let fog_2d = binding::<Fog>(&world_256_2d);
    criterion_case!(group, "zone.evaluate-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                black_box(
                    evaluate_zones_2d(&world_256_2d, black_box(point), ZoneLayerMask::ALL, &fog_2d, base()).unwrap(),
                );
            }
        });
    });

    let (multi_3d, b3) = crowded_multi_type_world_3d();
    let snap_multi_3d = acacia_zone::engine::snapshot_3d(&multi_3d);
    let (multi_2d, b2) = crowded_multi_type_world_2d();
    let snap_multi_2d = acacia_zone::engine::snapshot_2d(&multi_2d);

    criterion_case!(group, "zone.query-only-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                black_box(snap_multi_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.query-only-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                black_box(snap_multi_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });

    let mut buf_256 = ZoneQueryBuffer::new(workload::ZONES).unwrap();
    criterion_case!(group, "zone.query-into-resolve-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.query-into-resolve-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.resolve-all-render-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                resolve_all_render_3d(&q, &b3);
            }
        });
    });
    criterion_case!(group, "zone.resolve-all-render-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                resolve_all_render_2d(&q, &b2);
            }
        });
    });

    criterion_case!(group, "zone.multi-output-render-256.3d", |bencher| {
        bencher.iter(|| eval_multi_output_3d(&snap_multi_3d, &b3, &mut buf_256));
    });
    criterion_case!(group, "zone.multi-output-render-256.2d", |bencher| {
        bencher.iter(|| eval_multi_output_2d(&snap_multi_2d, &b2, &mut buf_256));
    });

    criterion_case!(group, "zone.audio-normalized-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b3.audio, audio_base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.audio-normalized-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b2.audio, audio_base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.audio-listener-block-256.3d", |bencher| {
        bencher.iter(|| eval_audio_listener_block_3d(&snap_multi_3d, &b3, &mut buf_256));
    });
    criterion_case!(group, "zone.audio-listener-block-256.2d", |bencher| {
        bencher.iter(|| eval_audio_listener_block_2d(&snap_multi_2d, &b2, &mut buf_256));
    });

    // 4,096-zone sparse workloads (BVH decision workload).
    let (sparse_3d, sb3) = sparse_world_3d();
    let snap_sparse_3d = acacia_zone::engine::snapshot_3d(&sparse_3d);
    let (sparse_2d, sb2) = sparse_world_2d();
    let snap_sparse_2d = acacia_zone::engine::snapshot_2d(&sparse_2d);
    let mut buf_sparse = ZoneQueryBuffer::new(32).unwrap();

    criterion_case!(group, "zone.sparse-4096.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_sparse_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.sparse-4096.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_sparse_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.sparse-4096.query-only.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                black_box(snap_sparse_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.sparse-4096.query-only.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                black_box(snap_sparse_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.sparse-4096.query-into-resolve.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_sparse_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.sparse-4096.query-into-resolve.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_sparse_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.sparse-4096.masked.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_sparse_3d
                    .query_into(black_box(point), ZoneLayerMask::DEFAULT, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.sparse-4096.masked.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_sparse_2d
                    .query_into(black_box(point), ZoneLayerMask::DEFAULT, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.sparse-4096.worst-point.3d", |bencher| {
        bencher.iter(|| {
            let q = snap_sparse_3d
                .query(black_box(POINTS_3D[3]), ZoneLayerMask::ALL)
                .unwrap();
            black_box(q.resolve(&sb3.fog, base(), None).unwrap());
        });
    });
    criterion_case!(group, "zone.sparse-4096.worst-point.2d", |bencher| {
        bencher.iter(|| {
            let q = snap_sparse_2d
                .query(black_box(POINTS_2D[3]), ZoneLayerMask::ALL)
                .unwrap();
            black_box(q.resolve(&sb2.fog, base(), None).unwrap());
        });
    });

    // Complex shape workloads (Capsule, Cylinder, 16-vertex ConvexHull; Capsule, notched concave Polygon).
    let (complex_3d, cb3) = complex_shapes_world_3d();
    let snap_complex_3d = acacia_zone::engine::snapshot_3d(&complex_3d);
    let (complex_2d, cb2) = complex_shapes_world_2d();
    let snap_complex_2d = acacia_zone::engine::snapshot_2d(&complex_2d);

    criterion_case!(group, "zone.shapes-complex-256.3d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_3D {
                let q = snap_complex_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&cb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.shapes-complex-256.2d", |bencher| {
        bencher.iter(|| {
            for point in POINTS_2D {
                let q = snap_complex_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&cb2.fog, base(), None).unwrap());
            }
        });
    });

    // Clean no-op prepare and dirty snapshot rebuilds.
    let (mut clean_3d, _) = sparse_world_3d();
    prepare_zones(&mut clean_3d);
    let (mut clean_2d, _) = sparse_world_2d();
    prepare_zones(&mut clean_2d);

    criterion_case!(group, "zone.rebuild.clean-4096.3d", |bencher| {
        bencher.iter(|| prepare_zones(&mut clean_3d));
    });
    criterion_case!(group, "zone.rebuild.clean-4096.2d", |bencher| {
        bencher.iter(|| prepare_zones(&mut clean_2d));
    });

    let dirty_256_3d = RefCell::new(DirtyZoneRig3D::new(false));
    criterion_case!(group, "zone.rebuild.dirty-zone-256.3d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_256_3d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_256_3d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });
    let dirty_256_2d = RefCell::new(DirtyZoneRig2D::new(false));
    criterion_case!(group, "zone.rebuild.dirty-zone-256.2d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_256_2d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_256_2d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });

    let dirty_4096_3d = RefCell::new(DirtyZoneRig3D::new(true));
    criterion_case!(group, "zone.rebuild.dirty-zone-4096.3d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_4096_3d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_4096_3d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });
    let dirty_4096_2d = RefCell::new(DirtyZoneRig2D::new(true));
    criterion_case!(group, "zone.rebuild.dirty-zone-4096.2d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_4096_2d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_4096_2d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });

    let dirty_profile_3d = RefCell::new(DirtyProfileRig::new_3d());
    criterion_case!(group, "zone.rebuild.dirty-profile-256.3d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_profile_3d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_profile_3d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });
    let dirty_profile_2d = RefCell::new(DirtyProfileRig::new_2d());
    criterion_case!(group, "zone.rebuild.dirty-profile-256.2d", |bencher| {
        bencher.iter_batched_ref(
            || dirty_profile_2d.borrow_mut().dirty_next(),
            |()| prepare_zones(&mut dirty_profile_2d.borrow_mut().world),
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, run);
criterion::criterion_main!(benches);
