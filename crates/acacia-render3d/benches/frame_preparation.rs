use acacia_benchmark_support::criterion_case;
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render3d::{SkinInfluence, SkinnedMeshRenderer3D};
use criterion::{criterion_group, criterion_main, Criterion};
use glam::Mat4;
use std::hint::black_box;

const VERTEX_COUNT: usize = 16_384;
const JOINT_COUNT: usize = 64;

fn synthetic_mesh(seed: u64) -> Mesh {
    let seed_offset = (seed & 0xff) as f32 / 255.0;
    let mut positions = Vec::with_capacity(VERTEX_COUNT);
    let mut normals = Vec::with_capacity(VERTEX_COUNT);
    let mut uvs = Vec::with_capacity(VERTEX_COUNT);
    let mut tangents = Vec::with_capacity(VERTEX_COUNT);
    for index in 0..VERTEX_COUNT {
        let x = (index % 128) as f32 / 127.0;
        let y = (index / 128) as f32 / 127.0;
        positions.push([x, y, seed_offset * 0.01]);
        normals.push([0.0, 0.0, 1.0]);
        uvs.push([x, y]);
        tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    let triangle_index_count = VERTEX_COUNT / 3 * 3;
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents,
        indices: (0..triangle_index_count as u32).collect(),
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 0.01],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn synthetic_skinning() -> (Vec<Mat4>, Vec<SkinInfluence>) {
    let matrices = vec![Mat4::IDENTITY; JOINT_COUNT];
    let influences = (0..VERTEX_COUNT)
        .map(|index| SkinInfluence {
            joints: [(index % JOINT_COUNT) as u16, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        })
        .collect();
    (matrices, influences)
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["3d-minimal"])
        .expect("3d-minimal sample must be valid before Render3D benchmarks run");
    let mesh = synthetic_mesh(samples.workload_seed("3d-minimal").unwrap());
    let (matrices, influences) = synthetic_skinning();
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(matrices.clone(), influences.clone());

    let mut group = c.benchmark_group("render3d_frame_preparation");
    group.sample_size(10);
    criterion_case!(group, "render3d.skinning.static-inputs.16384", |bencher| {
        bencher.iter(|| {
            renderer.set_skinning(matrices.clone(), influences.clone());
            black_box(renderer.geometry_revision());
        });
    },);
    criterion_case!(group, "render3d.skinning.cpu-deform.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let mut animated = matrices.clone();
            animated[1] = Mat4::from_rotation_y(frame as f32 * 0.0001);
            renderer.set_skin_matrices(animated);
            black_box(renderer.build_vertex_bytes(&mesh).unwrap());
        });
    },);
    criterion_case!(group, "render3d.morph.cpu-deform.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let amount = (frame as f32 * 0.0001).sin() * 0.01;
            renderer.set_morph_deltas(
                vec![[amount, 0.0, 0.0]; VERTEX_COUNT],
                vec![[0.0, amount, 0.0]; VERTEX_COUNT],
            );
            black_box(renderer.build_vertex_bytes(&mesh).unwrap());
        });
    },);
    group.finish();
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
