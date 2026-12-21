use acacia_benchmark_support::criterion_case;
use acacia_core::HeightmapFormat;
use acacia_terrain::tile_loader::{derived::rebuild_derived_tile_data, payload::decode_tile, payload::encode_tile};
use acacia_terrain::{
    HoleMask, TileSampleData, compute_clipmap_state, sample_height_bilinear, try_sample_height_with_holes,
    try_sample_terrain_height_world_xz,
};
use criterion::{Criterion, criterion_main};
use glam::{UVec2, Vec2};
use std::hint::black_box;
use std::sync::OnceLock;

static SAMPLE_SEED: OnceLock<u64> = OnceLock::new();

fn sample_seed() -> u64 {
    *SAMPLE_SEED.get().expect("benchmark sample seed is initialized")
}

fn build_heightmap(resolution: u32) -> Vec<u8> {
    let count = (resolution * resolution) as usize;
    let mut out = Vec::with_capacity(count * 2);
    for i in 0..count {
        let v = ((i as u64 * u16::MAX as u64) / count.max(1) as u64) as u16;
        let v = v.wrapping_add(sample_seed() as u16);
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn bench_sample_height_bilinear(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let resolution = 1025;
    let heightmap = build_heightmap(resolution);
    criterion_case!(c, "terrain.sample-height-bilinear.1025", |b| {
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

fn bench_try_sample_height_with_holes(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let resolution = 1025;
    let heightmap = build_heightmap(resolution);
    let mask = HoleMask::new(resolution);
    criterion_case!(c, "terrain.sample-height-holes.1025", |b| {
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

fn bench_try_sample_terrain_height_world_xz(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let resolution = 513;
    let heightmap = build_heightmap(resolution);
    let mask = HoleMask::new(resolution);
    criterion_case!(c, "terrain.sample-world-height.513", |b| {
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

fn bench_compute_clipmap_state(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let offset = (sample_seed() % 101) as f32;
    criterion_case!(c, "terrain.compute-clipmap.6-levels", |b| {
        b.iter(|| {
            let state = compute_clipmap_state(black_box(Vec2::new(1234.5 + offset, -678.9 - offset)), 6, 64, 1.0);
            black_box(state)
        })
    });
}

fn bench_encode_decode_tile(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let resolution = 65;
    let pixels = (resolution * resolution) as usize;
    let mut tile = acacia_terrain::engine::terrain3d::new_terrain_tile_data(
        acacia_terrain::engine::terrain3d::TerrainTileDataFields {
            coord: UVec2::ZERO,
            heightmap: build_heightmap(resolution),
            heightmap_mips: Vec::new(),
            splatmaps: vec![vec![sample_seed() as u8; pixels * 4]],
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        },
    );
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, (0.0, 1.0), 1.0)
        .expect("derive benchmark tile data");

    criterion_case!(c, "terrain.encode-tile.65", |b| {
        b.iter(|| {
            let bytes = encode_tile(black_box(&tile), HeightmapFormat::R16Unorm).unwrap();
            black_box(bytes)
        })
    });

    let bytes = encode_tile(&tile, HeightmapFormat::R16Unorm).unwrap();
    criterion_case!(c, "terrain.decode-tile.65", |b| {
        b.iter(|| {
            let decoded = decode_tile(black_box(&bytes)).unwrap();
            black_box(decoded)
        })
    });
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before terrain benchmarks run");
    SAMPLE_SEED
        .set(samples.workload_seed("sample-3d-minimal").unwrap())
        .expect("benchmark sample seed is initialized once");
    bench_sample_height_bilinear(c);
    bench_try_sample_height_with_holes(c);
    bench_try_sample_terrain_height_world_xz(c);
    bench_compute_clipmap_state(c);
    bench_encode_decode_tile(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
