use std::cell::RefCell;
use std::hint::black_box;
use std::time::{Duration, Instant};

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases, record_measurement};
use acacia_zone::engine::{evaluate_zones_2d, evaluate_zones_3d, prepare_zones};
use acacia_zone::{self as zone_api, ZoneLayerMask, ZoneQueryBuffer};
use criterion::{Bencher, Criterion, Throughput, criterion_group, criterion_main};
use glam::{Vec2, Vec3};

#[path = "support/zone.rs"]
mod workload;

use workload::{
    DirtyProfileRig, DirtyZoneRig2D, DirtyZoneRig3D, Fog, POINTS_2D, POINTS_3D, audio_base, base, binding,
    complex_shapes_world_2d, complex_shapes_world_3d, crowded_multi_type_world_2d, crowded_multi_type_world_3d,
    crowded_world, crowded_world_2d, eval_audio_listener_block_2d, eval_audio_listener_block_3d, eval_multi_output_2d,
    eval_multi_output_3d, resolve_all_render_2d, resolve_all_render_3d, sparse_world_2d, sparse_world_3d,
};

const OBSERVATIONS: usize = 32;
const BATCH_LOOPS: usize = 16;

fn measure_steady(bencher: &mut Bencher<'_>, evals_per_call: usize, mut routine: impl FnMut()) {
    let record_mode = std::env::var_os("ACACIA_BENCH_OUTPUT").is_some();
    bencher.iter_custom(|iters| {
        if record_mode {
            for _ in 0..8 {
                routine();
            }
            let mut total = Duration::ZERO;
            let denom = (BATCH_LOOPS * evals_per_call) as f64;
            for _ in 0..OBSERVATIONS {
                let start = Instant::now();
                for _ in 0..BATCH_LOOPS {
                    routine();
                }
                let elapsed = start.elapsed();
                // Normalize 8-point loop cases to per-point nanoseconds when recording.
                record_measurement("nanoseconds", elapsed.as_nanos() as f64 / denom);
                total += elapsed;
            }
            return total;
        }
        let start = Instant::now();
        for _ in 0..iters {
            routine();
        }
        start.elapsed()
    });
}

fn measure_rebuild(bencher: &mut Bencher<'_>, mut dirty: impl FnMut(), mut rebuild: impl FnMut()) {
    let record_mode = std::env::var_os("ACACIA_BENCH_OUTPUT").is_some();
    bencher.iter_custom(|iters| {
        if record_mode {
            for _ in 0..8 {
                dirty();
                rebuild();
            }
            let mut total = Duration::ZERO;
            for _ in 0..OBSERVATIONS {
                dirty();
                let start = Instant::now();
                rebuild();
                let elapsed = start.elapsed();
                record_measurement("nanoseconds", elapsed.as_nanos() as f64);
                total += elapsed;
            }
            return total;
        }
        let mut total = Duration::ZERO;
        for _ in 0..iters {
            dirty();
            let start = Instant::now();
            rebuild();
            total += start.elapsed();
        }
        total
    });
}

fn configure_group<'a>(
    criterion: &'a mut Criterion,
    name: &str,
    elements: u64,
) -> criterion::BenchmarkGroup<'a, criterion::measurement::WallTime> {
    let mut group = criterion.benchmark_group(name);
    group.warm_up_time(Duration::from_millis(250));
    group.measurement_time(Duration::from_millis(600));
    group.sample_size(50);
    group.throughput(Throughput::Elements(elements));
    group
}

fn benchmark_suite(criterion: &mut Criterion) {
    eprintln!(
        "zone evaluation realtime budget: {:?} per point",
        workload::REALTIME_BUDGET
    );
    let mut world_256_3d = crowded_world();
    prepare_zones(&mut world_256_3d);
    let fog_3d = binding::<Fog>(&world_256_3d);
    let mut world_256_2d = crowded_world_2d();
    prepare_zones(&mut world_256_2d);
    let fog_2d = binding::<Fog>(&world_256_2d);

    let (multi_3d, b3) = crowded_multi_type_world_3d();
    let snap_multi_3d = acacia_zone::engine::snapshot_3d(&multi_3d);
    let (multi_2d, b2) = crowded_multi_type_world_2d();
    let snap_multi_2d = acacia_zone::engine::snapshot_2d(&multi_2d);

    let (sparse_3d, sb3) = sparse_world_3d();
    let snap_sparse_3d = acacia_zone::engine::snapshot_3d(&sparse_3d);
    let (sparse_2d, sb2) = sparse_world_2d();
    let snap_sparse_2d = acacia_zone::engine::snapshot_2d(&sparse_2d);

    let (complex_3d, cb3) = complex_shapes_world_3d();
    let snap_complex_3d = acacia_zone::engine::snapshot_3d(&complex_3d);
    let (complex_2d, cb2) = complex_shapes_world_2d();
    let snap_complex_2d = acacia_zone::engine::snapshot_2d(&complex_2d);

    let mut buf_256 = ZoneQueryBuffer::new(workload::ZONES).unwrap();
    let mut buf_sparse = ZoneQueryBuffer::new(32).unwrap();

    // 8-point loop cases (throughput reports per-point; record_measurement writes per-point ns).
    let mut group = configure_group(criterion, "zone_wall_8pt", 8);

    criterion_case!(group, "zone.wall.evaluate-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                black_box(
                    evaluate_zones_3d(&world_256_3d, black_box(point), ZoneLayerMask::ALL, &fog_3d, base()).unwrap(),
                );
            }
        });
    });
    criterion_case!(group, "zone.wall.evaluate-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                black_box(
                    evaluate_zones_2d(&world_256_2d, black_box(point), ZoneLayerMask::ALL, &fog_2d, base()).unwrap(),
                );
            }
        });
    });

    criterion_case!(group, "zone.wall.query-only-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                black_box(snap_multi_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.query-only-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                black_box(snap_multi_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.query-into-resolve-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.query-into-resolve-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.resolve-all-render-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                resolve_all_render_3d(&q, &b3);
            }
        });
    });
    criterion_case!(group, "zone.wall.resolve-all-render-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                resolve_all_render_2d(&q, &b2);
            }
        });
    });

    criterion_case!(group, "zone.wall.audio-normalized-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_multi_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b3.audio, audio_base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.audio-normalized-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_multi_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&b2.audio, audio_base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.sparse-4096.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_sparse_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_sparse_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.sparse-4096.query-only.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                black_box(snap_sparse_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.query-only.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                black_box(snap_sparse_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.sparse-4096.query-into-resolve.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_sparse_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.query-into-resolve.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_sparse_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.sparse-4096.masked.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_sparse_3d
                    .query_into(black_box(point), ZoneLayerMask::DEFAULT, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.masked.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_sparse_2d
                    .query_into(black_box(point), ZoneLayerMask::DEFAULT, &mut buf_sparse)
                    .unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            }
        });
    });

    criterion_case!(group, "zone.wall.shapes-complex-256.3d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_3D {
                let q = snap_complex_3d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&cb3.fog, base(), None).unwrap());
            }
        });
    });
    criterion_case!(group, "zone.wall.shapes-complex-256.2d", |bencher| {
        measure_steady(bencher, 8, || {
            for point in POINTS_2D {
                let q = snap_complex_2d
                    .query_into(black_box(point), ZoneLayerMask::ALL, &mut buf_256)
                    .unwrap();
                black_box(q.resolve(&cb2.fog, base(), None).unwrap());
            }
        });
    });

    group.finish();

    // Multi-output / audio-block fan-out and pure AABB scan cases.
    let mut group = configure_group(criterion, "zone_wall_fanout", 1);

    criterion_case!(group, "zone.wall.multi-output-render-256.3d", |bencher| {
        measure_steady(bencher, 1, || eval_multi_output_3d(&snap_multi_3d, &b3, &mut buf_256));
    });
    criterion_case!(group, "zone.wall.multi-output-render-256.2d", |bencher| {
        measure_steady(bencher, 1, || eval_multi_output_2d(&snap_multi_2d, &b2, &mut buf_256));
    });
    criterion_case!(group, "zone.wall.audio-listener-block-256.3d", |bencher| {
        measure_steady(bencher, 1, || {
            eval_audio_listener_block_3d(&snap_multi_3d, &b3, &mut buf_256)
        });
    });
    criterion_case!(group, "zone.wall.audio-listener-block-256.2d", |bencher| {
        measure_steady(bencher, 1, || {
            eval_audio_listener_block_2d(&snap_multi_2d, &b2, &mut buf_256)
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.aabb-scan-only.3d", |bencher| {
        measure_steady(bencher, 1, || {
            black_box(
                snap_sparse_3d
                    .query_into(black_box(Vec3::splat(-50.0)), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap(),
            );
        });
    });
    criterion_case!(group, "zone.wall.sparse-4096.aabb-scan-only.2d", |bencher| {
        measure_steady(bencher, 1, || {
            black_box(
                snap_sparse_2d
                    .query_into(black_box(Vec2::splat(-50.0)), ZoneLayerMask::ALL, &mut buf_sparse)
                    .unwrap(),
            );
        });
    });

    group.finish();

    // Individually timed single-point cases for tail reporting (no loop averaging).
    let mut group = configure_group(criterion, "zone_wall_single_point", 1);

    criterion_parameterized_cases!(
        group,
        [
            ("zone.wall.sparse-4096.3d.p0", 0usize),
            ("zone.wall.sparse-4096.3d.p1", 1usize),
            ("zone.wall.sparse-4096.3d.p2", 2usize),
            ("zone.wall.sparse-4096.3d.p3", 3usize),
            ("zone.wall.sparse-4096.3d.p4", 4usize),
            ("zone.wall.sparse-4096.3d.p5", 5usize),
            ("zone.wall.sparse-4096.3d.p6", 6usize),
            ("zone.wall.sparse-4096.3d.p7", 7usize),
        ],
        |bencher, &idx| {
            let point = POINTS_3D[idx];
            measure_steady(bencher, 1, || {
                let q = snap_sparse_3d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb3.fog, base(), None).unwrap());
            });
        }
    );

    criterion_parameterized_cases!(
        group,
        [
            ("zone.wall.sparse-4096.2d.p0", 0usize),
            ("zone.wall.sparse-4096.2d.p1", 1usize),
            ("zone.wall.sparse-4096.2d.p2", 2usize),
            ("zone.wall.sparse-4096.2d.p3", 3usize),
            ("zone.wall.sparse-4096.2d.p4", 4usize),
            ("zone.wall.sparse-4096.2d.p5", 5usize),
            ("zone.wall.sparse-4096.2d.p6", 6usize),
            ("zone.wall.sparse-4096.2d.p7", 7usize),
        ],
        |bencher, &idx| {
            let point = POINTS_2D[idx];
            measure_steady(bencher, 1, || {
                let q = snap_sparse_2d.query(black_box(point), ZoneLayerMask::ALL).unwrap();
                black_box(q.resolve(&sb2.fog, base(), None).unwrap());
            });
        }
    );

    criterion_parameterized_cases!(
        group,
        [
            ("zone.wall.evaluate-256.3d.p0", 0usize),
            ("zone.wall.evaluate-256.3d.p1", 1usize),
            ("zone.wall.evaluate-256.3d.p2", 2usize),
            ("zone.wall.evaluate-256.3d.p3", 3usize),
            ("zone.wall.evaluate-256.3d.p4", 4usize),
            ("zone.wall.evaluate-256.3d.p5", 5usize),
            ("zone.wall.evaluate-256.3d.p6", 6usize),
            ("zone.wall.evaluate-256.3d.p7", 7usize),
        ],
        |bencher, &idx| {
            let point = POINTS_3D[idx];
            measure_steady(bencher, 1, || {
                black_box(
                    evaluate_zones_3d(&world_256_3d, black_box(point), ZoneLayerMask::ALL, &fog_3d, base()).unwrap(),
                );
            });
        }
    );

    criterion_parameterized_cases!(
        group,
        [
            ("zone.wall.evaluate-256.2d.p0", 0usize),
            ("zone.wall.evaluate-256.2d.p1", 1usize),
            ("zone.wall.evaluate-256.2d.p2", 2usize),
            ("zone.wall.evaluate-256.2d.p3", 3usize),
            ("zone.wall.evaluate-256.2d.p4", 4usize),
            ("zone.wall.evaluate-256.2d.p5", 5usize),
            ("zone.wall.evaluate-256.2d.p6", 6usize),
            ("zone.wall.evaluate-256.2d.p7", 7usize),
        ],
        |bencher, &idx| {
            let point = POINTS_2D[idx];
            measure_steady(bencher, 1, || {
                black_box(
                    evaluate_zones_2d(&world_256_2d, black_box(point), ZoneLayerMask::ALL, &fog_2d, base()).unwrap(),
                );
            });
        }
    );

    group.finish();

    // Clean no-op prepare and dirty snapshot rebuilds.
    let mut group = configure_group(criterion, "zone_wall_rebuild", 1);
    let (mut clean_3d, _) = sparse_world_3d();
    prepare_zones(&mut clean_3d);
    let (mut clean_2d, _) = sparse_world_2d();
    prepare_zones(&mut clean_2d);

    criterion_case!(group, "zone.wall.rebuild.clean-4096.3d", |bencher| {
        measure_steady(bencher, 1, || prepare_zones(&mut clean_3d));
    });
    criterion_case!(group, "zone.wall.rebuild.clean-4096.2d", |bencher| {
        measure_steady(bencher, 1, || prepare_zones(&mut clean_2d));
    });

    let dirty_256_3d = RefCell::new(DirtyZoneRig3D::new(false));
    criterion_case!(group, "zone.wall.rebuild.dirty-zone-256.3d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_256_3d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_256_3d.borrow_mut().world),
        );
    });
    let dirty_256_2d = RefCell::new(DirtyZoneRig2D::new(false));
    criterion_case!(group, "zone.wall.rebuild.dirty-zone-256.2d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_256_2d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_256_2d.borrow_mut().world),
        );
    });

    let dirty_4096_3d = RefCell::new(DirtyZoneRig3D::new(true));
    criterion_case!(group, "zone.wall.rebuild.dirty-zone-4096.3d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_4096_3d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_4096_3d.borrow_mut().world),
        );
    });
    let dirty_4096_2d = RefCell::new(DirtyZoneRig2D::new(true));
    criterion_case!(group, "zone.wall.rebuild.dirty-zone-4096.2d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_4096_2d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_4096_2d.borrow_mut().world),
        );
    });

    let dirty_profile_3d = RefCell::new(DirtyProfileRig::new_3d());
    criterion_case!(group, "zone.wall.rebuild.dirty-profile-256.3d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_profile_3d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_profile_3d.borrow_mut().world),
        );
    });
    let dirty_profile_2d = RefCell::new(DirtyProfileRig::new_2d());
    criterion_case!(group, "zone.wall.rebuild.dirty-profile-256.2d", |bencher| {
        measure_rebuild(
            bencher,
            || dirty_profile_2d.borrow_mut().dirty_next(),
            || prepare_zones(&mut dirty_profile_2d.borrow_mut().world),
        );
    });

    group.finish();
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
