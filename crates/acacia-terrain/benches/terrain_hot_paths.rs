//! Criterion benches for the terrain crate's hot paths.
//!
//! Spec the design notes §16 calls out perf budgets for the
//! streaming tick, the per-frame upload cost, and per-tile draw
//! cost. The Rust-only side of those budgets — heightmap sampling,
//! clipmap state computation, tile blob encode/decode — runs every
//! frame and benefits from a baseline benchmark so a future
//! optimisation (or regression) lands with measurable evidence.
//!
//! Run via `cargo bench -p acacia-terrain`. Each bench group prints
//! a per-sample ns/op figure that comparing baselines should
//! reference.
//!
//! Bench scope deliberately excludes GPU paths — those need a
//! real adapter + per-platform timing that doesn't reproduce in
//! Criterion's sandbox. The CPU-side hot paths covered here are
//! the ones most likely to surface in profiler captures.

use acacia_terrain::tile_loader::{decode_tile, encode_tile};
use acacia_terrain::{
    compute_clipmap_state, sample_height_bilinear, try_sample_height_with_holes,
    try_sample_terrain_height_world_xz, HeightmapFormat, HoleMask, TerrainTileData, TileSampleData,
};
use criterion::{criterion_group, criterion_main, Criterion};
use glam::{UVec2, Vec2};
use std::hint::black_box;

fn build_heightmap(resolution: u32) -> Vec<u8> {
    // Linear ramp so the bilinear filter actually does work
    // (constant payload would short-circuit to the same value
    // every time and skew the measurement).
    let count = (resolution * resolution) as usize;
    let mut out = Vec::with_capacity(count * 2);
    for i in 0..count {
        let v = ((i as u64 * u16::MAX as u64) / count.max(1) as u64) as u16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn bench_sample_height_bilinear(c: &mut Criterion) {
    let resolution = 1025;
    let heightmap = build_heightmap(resolution);
    c.bench_function("sample_height_bilinear/1025", |b| {
        b.iter(|| {
            let value = sample_height_bilinear(
                black_box(&heightmap),
                HeightmapFormat::R16Unorm,
                resolution,
                (0.0, 100.0),
                (0.3, 0.7),
            );
            black_box(value)
        })
    });
}

fn bench_try_sample_height_with_holes(c: &mut Criterion) {
    let resolution = 1025;
    let heightmap = build_heightmap(resolution);
    let mask = HoleMask::new(resolution);
    c.bench_function("try_sample_height_with_holes/1025_no_holes", |b| {
        b.iter(|| {
            let value = try_sample_height_with_holes(
                black_box(&heightmap),
                HeightmapFormat::R16Unorm,
                resolution,
                (0.0, 100.0),
                (0.3, 0.7),
                Some(&mask),
            )
            .unwrap();
            black_box(value)
        })
    });
}

fn bench_try_sample_terrain_height_world_xz(c: &mut Criterion) {
    let resolution = 513;
    let heightmap = build_heightmap(resolution);
    let mask = HoleMask::new(resolution);
    c.bench_function("try_sample_terrain_height_world_xz/513_single_tile", |b| {
        b.iter(|| {
            let value = try_sample_terrain_height_world_xz(
                UVec2::new(1, 1),
                256.0,
                (0.0, 100.0),
                black_box((128.0, 128.0)),
                |_| {
                    Some(TileSampleData {
                        heightmap: &heightmap,
                        format: HeightmapFormat::R16Unorm,
                        hole_mask: Some(&mask),
                        resolution,
                    })
                },
            )
            .unwrap();
            black_box(value)
        })
    });
}

fn bench_compute_clipmap_state(c: &mut Criterion) {
    // Spec defaults: 6 LOD rings, 64 base resolution, 1 m finest cell.
    c.bench_function("compute_clipmap_state/6_levels_64_base", |b| {
        b.iter(|| {
            let state = compute_clipmap_state(black_box(Vec2::new(1234.5, -678.9)), 6, 64, 1.0);
            black_box(state)
        })
    });
}

fn bench_encode_decode_tile(c: &mut Criterion) {
    let resolution = 65;
    let pixels = (resolution * resolution) as usize;
    let tile = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: build_heightmap(resolution),
        heightmap_mips: Vec::new(),
        splatmaps: vec![vec![0xabu8; pixels * 4]],
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; pixels],
        normal_map: Vec::new(),
    };

    c.bench_function("encode_tile/65_one_splatmap", |b| {
        b.iter(|| {
            let bytes = encode_tile(black_box(&tile), HeightmapFormat::R16Unorm).unwrap();
            black_box(bytes)
        })
    });

    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).unwrap();
    c.bench_function("decode_tile/65_one_splatmap", |b| {
        b.iter(|| {
            let decoded = decode_tile(black_box(&bytes)).unwrap();
            black_box(decoded)
        })
    });
}

criterion_group!(
    benches,
    bench_sample_height_bilinear,
    bench_try_sample_height_with_holes,
    bench_try_sample_terrain_height_world_xz,
    bench_compute_clipmap_state,
    bench_encode_decode_tile,
);
criterion_main!(benches);
