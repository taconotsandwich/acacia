use acacia_benchmark_support::criterion_case;
use acacia_render3d::{SkinInfluence, SkinnedMeshRenderer3D};
use criterion::{Criterion, criterion_main};
use glam::Mat4;
use std::hint::black_box;

const VERTEX_COUNT: usize = 16_384;
const JOINT_COUNT: usize = 64;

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

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before Render3D benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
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
    criterion_case!(group, "render3d.skinning.input-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let mut animated = matrices.clone();
            animated[1] = Mat4::from_rotation_y(frame as f32 * 0.0001);
            renderer.set_skin_matrices(animated);
            black_box(renderer.geometry_revision());
        });
    },);
    criterion_case!(group, "render3d.morph.aggregate-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let amount = (frame as f32 * 0.0001).sin() * 0.01;
            renderer.set_morph_deltas(
                vec![[amount, 0.0, 0.0]; VERTEX_COUNT],
                vec![[0.0, amount, 0.0]; VERTEX_COUNT],
            );
            black_box(renderer.geometry_revision());
        });
    },);
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
