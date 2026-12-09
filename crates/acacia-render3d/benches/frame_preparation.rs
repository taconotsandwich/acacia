use acacia_benchmark_support::criterion_case;
use acacia_core::{AssetId, Entity, SkinInfluence};
use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
use acacia_loader::Handle;
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{
    InstanceBuffer, MaterialId, MeshFilter3D, MeshRenderer3D, SkinnedMeshRenderer3D, VisibilityBitset3D,
    extract_instance_buffer_system,
};
use criterion::{Bencher, Criterion, criterion_main};
use glam::{Mat4, Vec3};
use std::hint::black_box;

const VERTEX_COUNT: usize = 16_384;
const JOINT_COUNT: usize = 64;
/// One renderable in this many moves each frame, a different one each frame.
const MOVING_EVERY: usize = 100;

/// A world of `count` visible cubes sharing one mesh and one material.
fn static_scene(count: usize) -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");
    world.insert_resource(InstanceBuffer::new());
    let mesh = Handle::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());
    let material = MaterialId(AssetId::new());
    let mut visibility = VisibilityBitset3D::new();
    let entities: Vec<Entity> = (0..count)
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
    let last = entities.iter().map(|entity| entity.index()).max().unwrap_or(0);
    visibility.resize(last as usize + 1);
    for entity in &entities {
        visibility.set(entity.index(), true);
    }
    world.insert_resource(visibility);
    (world, entities)
}

/// One frame of `count` cubes, one in [`MOVING_EVERY`] of them moving: the
/// records the frame's draws read, brought up to date.
fn mostly_static(bencher: &mut Bencher<'_, acacia_benchmark_support::Instructions>, count: usize) {
    let (mut world, entities) = static_scene(count);
    let mut extract = extract_instance_buffer_system.into_system();
    extract.initialize(&mut world);
    extract.run(&mut world);
    let mut frame = 0_usize;
    bencher.iter(|| {
        frame += 1;
        for &entity in entities.iter().skip(frame % MOVING_EVERY).step_by(MOVING_EVERY) {
            world.get_component_mut::<GlobalTransform3D>(entity).unwrap().position.y = frame as f32;
        }
        extract.run(&mut world);
        black_box(world.resource::<InstanceBuffer>().data().len());
    });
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
