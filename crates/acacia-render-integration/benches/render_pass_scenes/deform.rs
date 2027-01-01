//! The mesh deformation scenes: `count` copies of a sphere of `side` by
//! `side` vertices, morphed or simulated as cloth, whose inputs move every
//! frame so every frame deforms every vertex.

use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use std::f32::consts::PI;

#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::{AnimationPlugin3D, MorphTarget, MorphTargetRef, MorphWeights};
use acacia_app::{App, FrameExecution};
#[cfg(feature = "acacia-cloth")]
use acacia_cloth::engine::cloth_particles_mut;
#[cfg(feature = "acacia-cloth")]
use acacia_cloth::{Cloth, ClothParticle, ClothPlugin};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, Phase, Resource, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_mesh::primitives::sphere_mesh;
use acacia_render::FrameTargetDescriptor;
#[cfg(feature = "acacia-cloth")]
use acacia_render3d::MeshFilter;
use acacia_render3d::MeshVertexOverrideStore;
use glam::{Quat, Vec3};

use super::{HEIGHT, WIDTH, add_material, base_app, loaded, spawn_mesh, white};

/// Targets in each morph asset, every other one of them weighted.
#[cfg(feature = "acacia-animation3d")]
const TARGETS: usize = 8;
/// Frames that build the pipelines, upload the meshes and morph targets and
/// size the deformation buffers, so a timed frame does only per-frame work.
const WARM_UP_FRAMES: usize = 4;

/// Frames since the scene started, which drive its motion.
#[derive(Default)]
struct Clock(u32);

impl Resource for Clock {}

/// A weight or scale between 0.25 and 0.6875 that changes every step.
fn wave(step: u32) -> f32 {
    0.25 + (step % 8) as f32 / 16.0
}

/// [`base_app`] looking down -Z at the scene, with the resources both
/// deformations publish their vertices through.
fn deform_app(gpu: &GpuDevice) -> App {
    let (mut app, camera) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(
        wt.position().to_glam(),
        Quat::from_rotation_y(PI),
        wt.scale().to_glam(),
    );
    app.add_resource(Clock::default());
    app.add_resource(MeshVertexOverrideStore::new());
    app
}

/// The `index`th of `count` spheres, in rows of a square eight units ahead.
fn placement(index: usize, count: usize) -> WorldTransform3D {
    let columns = (count as f32).sqrt().ceil() as usize;
    let rows = count.div_ceil(columns);
    let offset = |cell: usize, cells: usize| 1.25 * (cell as f32 - (cells - 1) as f32 / 2.0);
    acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(
            offset(index % columns, columns),
            offset(index / columns, rows),
            -8.0,
        ))
        .to_world()
}

fn warm_up(app: &mut App, gpu: &GpuDevice) {
    for _ in 0..WARM_UP_FRAMES {
        app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().expect("warm-up frame completes");
    }
}

/// Deltas within `scale` per component, a different pattern per `seed`.
#[cfg(feature = "acacia-animation3d")]
fn deltas(vertex_count: usize, seed: usize, scale: f32) -> Vec<[f32; 3]> {
    (0..vertex_count)
        .map(|vertex| {
            std::array::from_fn(|axis| {
                let step = (vertex * 7 + seed * 13 + axis * 5) % 11;
                scale * (step as f32 / 5.0 - 1.0)
            })
        })
        .collect()
}

#[cfg(feature = "acacia-animation3d")]
fn target_name(target: usize) -> String {
    format!("target-{target}")
}

/// Morphed static meshes, one shared morph asset of [`TARGETS`] targets with
/// half of them weighted, every weight changing every frame.
#[cfg(feature = "acacia-animation3d")]
pub(crate) fn static_morph_scene(gpu: &GpuDevice, side: u32, count: usize) -> App {
    let mut app = deform_app(gpu);
    app.add_plugin(AnimationPlugin3D);
    let vertex_count = (side * side) as usize;
    let mesh = loaded(sphere_mesh(side - 1, side - 1));
    let morphs = loaded(acacia_animation3d::engine::morph_target_data_new(
        vertex_count as u32,
        (0..TARGETS)
            .map(|target| MorphTarget {
                name: target_name(target),
                default_weight: 0.0,
                position_deltas: deltas(vertex_count, target, 0.02),
                normal_deltas: deltas(vertex_count, target + TARGETS, 0.1),
            })
            .collect(),
    ));
    let material = add_material(&mut app, white());
    for index in 0..count {
        let entity = spawn_mesh(&mut app, mesh.clone(), material, placement(index, count));
        app.world
            .add_component(entity, MorphTargetRef { morphs: morphs.clone() });
        app.world.add_component(
            entity,
            MorphWeights {
                weights: (0..TARGETS)
                    .step_by(2)
                    .map(|target| (target_name(target), wave(target as u32)))
                    .collect(),
            },
        );
    }
    app.add_system(Phase::Update, move_weights);
    warm_up(&mut app, gpu);
    app
}

#[cfg(feature = "acacia-animation3d")]
fn move_weights(mut clock: ResMut<'_, Clock>, mut weights: Query<'_, &mut MorphWeights, Active>) {
    clock.0 += 1;
    for mut weights in weights.iter_mut() {
        for (index, (_, weight)) in weights.weights.iter_mut().enumerate() {
            *weight = wave(clock.0 + index as u32);
        }
    }
}

/// Cloth whose particles are all pinned, so the solver leaves them where
/// the scene puts them every frame: off the sphere by a per-particle wave.
#[cfg(feature = "acacia-cloth")]
pub(crate) fn cloth_scene(gpu: &GpuDevice, side: u32, count: usize) -> App {
    let mut app = deform_app(gpu);
    app.add_plugin(ClothPlugin);
    let mesh = sphere_mesh(side - 1, side - 1);
    let particles = acacia_mesh::engine::positions(&mesh)
        .iter()
        .map(|position| ClothParticle::new(Vec3::from_array(*position), 0.0))
        .collect::<Vec<_>>();
    let mesh = loaded(mesh);
    let material = add_material(&mut app, white());
    for index in 0..count {
        let entity = spawn_mesh(&mut app, mesh.clone(), material, placement(index, count));
        let mut cloth = Cloth::default();
        *cloth_particles_mut(&mut cloth) = particles.clone();
        app.world.add_component(entity, cloth);
    }
    app.add_system(Phase::Update, move_cloth);
    warm_up(&mut app, gpu);
    app
}

#[cfg(feature = "acacia-cloth")]
fn move_cloth(mut clock: ResMut<'_, Clock>, mut cloths: Query<'_, (&mut Cloth, &MeshFilter), Active>) {
    clock.0 += 1;
    for (mut cloth, filter) in cloths.iter_mut() {
        let Some(mesh) = acacia_render3d::engine::mesh_filter_handle(filter).get() else {
            continue;
        };
        for (index, (particle, rest)) in cloth_particles_mut(&mut cloth)
            .iter_mut()
            .zip(acacia_mesh::engine::positions(&mesh))
            .enumerate()
        {
            let scale = 1.0 + 0.1 * wave(clock.0 + index as u32);
            particle.position = Vec3::from_array(*rest) * scale;
        }
    }
}
