use acacia_benchmark_support::criterion_case;
use acacia_core::{AssetId, Entity, SkinInfluence, SkinInfluences};
use acacia_ecs::{World, WorldTransform3D};
use acacia_loader::Handle;
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{
    InstanceTable, MaterialId, MeshFilter, MeshRenderer, MorphTargetDeltas, MorphTargetSet, MorphTargetSource,
    MorphWeight, SkinnedMeshRenderer, install_instance_table, sync_instance_table,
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
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    install_instance_table(&mut world);
    let mesh = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, cube_mesh());
    let material = MaterialId(AssetId::new());
    let entities = (0..count)
        .map(|index| {
            let entity = world.spawn();
            world.add_component(
                entity,
                acacia_ecs::engine::world_transform_3d(
                    Vec3::new(index as f32, 0.0, 0.0),
                    glam::Quat::IDENTITY,
                    glam::Vec3::ONE,
                ),
            );
            world.add_component(entity, MeshFilter::new(mesh.clone()));
            world.add_component(entity, MeshRenderer::default().with_material(material));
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
            let global = world.get_component_mut::<WorldTransform3D>(entity).unwrap();
            let pos = Vec3::new(global.position().x, frame as f32, global.position().z);
            *global = acacia_ecs::engine::world_transform_3d(pos, global.rotation(), global.scale());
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

fn synthetic_skinning() -> (Vec<Mat4>, SkinInfluences) {
    let matrices = vec![Mat4::IDENTITY; JOINT_COUNT];
    let list = (0..VERTEX_COUNT)
        .map(|index| SkinInfluence {
            joint: (index % JOINT_COUNT) as u16,
            weight: 1.0,
        })
        .collect();
    let influences = SkinInfluences::new(vec![1; VERTEX_COUNT], list).expect("one influence per vertex");
    (matrices, influences)
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before Render3D benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
    let (matrices, influences) = synthetic_skinning();
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.clone(), influences.clone());

    let mut group = c.benchmark_group("render3d_frame_preparation");
    group.sample_size(10);
    criterion_case!(group, "render3d.skinning.static-inputs.16384", |bencher| {
        bencher.iter(|| {
            renderer.set_skinning(matrices.clone(), influences.clone());
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
        });
    },);
    criterion_case!(group, "render3d.skinning.input-update.16384", |bencher| {
        let mut frame = 0_u32;
        bencher.iter(|| {
            frame = frame.wrapping_add(1);
            let mut animated = matrices.clone();
            animated[1] = Mat4::from_rotation_y(frame as f32 * 0.0001);
            renderer.set_skin_matrices(animated);
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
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
            acacia_render3d::engine::skinned_mesh_set_morphs(
                &mut renderer,
                Arc::clone(&targets),
                vec![MorphWeight {
                    target: 0,
                    weight: amount,
                }],
            );
            black_box(acacia_render3d::engine::skinned_mesh_geometry_revision(&renderer));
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
