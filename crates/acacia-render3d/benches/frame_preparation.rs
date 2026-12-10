use acacia_benchmark_support::criterion_case;
use acacia_core::{AssetId, Entity, SkinInfluence};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_loader::Handle;
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{
    InstanceTable, MaterialId, MeshFilter3D, MeshRenderer3D, MorphTargetDeltas, MorphTargetSet, MorphTargetSource,
    MorphWeight, SkinnedMeshRenderer3D, install_instance_table, sync_instance_table,
};
use criterion::{Bencher, Criterion, criterion_main};
use glam::{Mat4, Vec3};
use std::hint::black_box;
use std::sync::Arc;

const VERTEX_COUNT: usize = 16_384;
const JOINT_COUNT: usize = 64;
/// One renderable in this many moves each frame, a different one each frame.
const MOVING_EVERY: usize = 100;

/// A world of `count` cubes sharing one mesh and one material, every one in
/// the instance table.
fn static_scene(count: usize) -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    install_instance_table(&mut world);
    let mesh = Handle::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());
    let material = MaterialId(AssetId::new());
    let entities = (0..count)
        .map(|index| {
            let entity = world.spawn();
            world.add_component(
                entity,
                GlobalTransform3D {
                    position: Vec3::new(index as f32, 0.0, 0.0),
                    ..Default::default()
                },
            );
            world.add_component(
                entity,
                MeshFilter3D {
                    mesh: mesh.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            world.add_component(
                entity,
                MeshRenderer3D {
                    material,
                    ..Default::default()
                },
            );
            entity
        })
        .collect();
    sync_instance_table(&mut world);
    (world, entities)
}

/// One frame of `count` cubes, one in [`MOVING_EVERY`] of them moving: the
/// records the frame's draws read, brought up to date.
fn mostly_static(bencher: &mut Bencher<'_, acacia_benchmark_support::Instructions>, count: usize) {
    let (mut world, entities) = static_scene(count);
    let mut frame = 0_usize;
    bencher.iter(|| {
        frame += 1;
        for &entity in entities.iter().skip(frame % MOVING_EVERY).step_by(MOVING_EVERY) {
            world.get_component_mut::<GlobalTransform3D>(entity).unwrap().position.y = frame as f32;
        }
        sync_instance_table(&mut world);
        black_box(world.resource::<InstanceTable>().pending_upload_count());
    });
}

/// One target moving every vertex along x, with normals along y.
struct SyntheticTarget {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl MorphTargetSource for SyntheticTarget {
    fn vertex_count(&self) -> u32 {
        VERTEX_COUNT as u32
    }

    fn target_count(&self) -> usize {
        1
    }

    fn target(&self, _index: usize) -> MorphTargetDeltas<'_> {
        MorphTargetDeltas {
            positions: &self.positions,
            normals: &self.normals,
        }
    }
}

fn synthetic_skinning() -> (Vec<Mat4>, Vec<SkinInfluence>) {
    let matrices = vec![Mat4::IDENTITY; JOINT_COUNT];
    let influences = (0..VERTEX_COUNT)
        .map(|index| SkinInfluence::from_arrays([(index % JOINT_COUNT) as u16, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]))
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
    let targets = Arc::new(MorphTargetSet::new(Arc::new(SyntheticTarget {
        positions: vec![[1.0, 0.0, 0.0]; VERTEX_COUNT],
        normals: vec![[0.0, 1.0, 0.0]; VERTEX_COUNT],
    })));
    criterion_case!(group, "render3d.morph.aggregate-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let amount = (frame as f32 * 0.0001).sin() * 0.01;
            renderer.set_morphs(
                Arc::clone(&targets),
                vec![MorphWeight {
                    target: 0,
                    weight: amount,
                }],
            );
            black_box(renderer.geometry_revision());
        });
    },);
    // Indie, AA and AAA scene sizes.
    criterion_case!(group, "render3d.instances.mostly-static.2000", |bencher| {
        mostly_static(bencher, 2_000);
    },);
    criterion_case!(group, "render3d.instances.mostly-static.20000", |bencher| {
        mostly_static(bencher, 20_000);
    },);
    criterion_case!(group, "render3d.instances.mostly-static.200000", |bencher| {
        mostly_static(bencher, 200_000);
    },);
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
