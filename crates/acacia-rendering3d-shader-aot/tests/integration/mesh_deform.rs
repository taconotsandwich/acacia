//! The mesh deformation kernels against the CPU maths they replaced: morph
//! targets summed in target order then skinned, unskinned and static morphs,
//! and the surface-frame kernel against acacia-mesh's normal and tangent
//! generators.

pub(crate) mod reference;

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_animation3d::systems::{evaluation::SkinnedMorphSyncCache, render_sync::sync_morph_targets_to_render};
use acacia_animation3d::{MorphTarget, MorphTargetRef, MorphWeights};
use acacia_core::{Aabb3D, Entity, SkinInfluence, SkinInfluences, Vector3};
use acacia_ecs::{Phase, Schedule, World};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuDevice};
use acacia_loader::AssetServer;
use acacia_mesh::{Mesh, MeshVertexAttributes, SURFACE_VERTEX_STRIDE};
use acacia_render3d::{
    MeshFilter, MeshVertexOverrideStore, MorphTargetSet, MorphWeight, SkinnedMeshGpuStore, SkinnedMeshRenderer,
};
use glam::{Mat4, Quat, Vec3};

use crate::deform_harness::{
    base_vertices, deform_renderer, deformer_store, read_buffer_bytes, read_f32, read_vertices, run_deformation,
    skinned_frame, static_morph_frame, static_morph_vertices,
};
use reference::{DeltaTargets, assert_vertices_close, grid_mesh, morphed_geometry, reference_vertices, wave_targets};

/// Two of three targets active, in target order, one weight negative.
const ACTIVE: [MorphWeight; 2] = [
    MorphWeight {
        target: 0,
        weight: 0.75,
    },
    MorphWeight {
        target: 2,
        weight: -0.4,
    },
];

#[test]
fn deform_kernel_morphs_then_skins_like_the_cpu_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::cube_mesh();
    let count = mesh.vertex_count();
    let targets = wave_targets(count, 3, 0.2);
    let matrices = vec![
        Mat4::from_scale_rotation_translation(
            Vec3::new(1.0, 1.5, 1.0),
            Quat::from_rotation_y(0.6),
            Vec3::new(0.25, -0.5, 1.0),
        ),
        Mat4::from_rotation_x(-0.4) * Mat4::from_translation(Vec3::new(0.0, 0.3, 0.0)),
    ];
    let counts = (0..count)
        .map(|vertex| if vertex % 2 == 0 { 2 } else { 1 })
        .collect::<Vec<u8>>();
    let list = (0..count)
        .flat_map(|vertex| {
            if vertex % 2 == 0 {
                vec![influence(0, 0.7), influence(1, 0.3)]
            } else {
                vec![influence(0, 1.0)]
            }
        })
        .collect();
    let influences = SkinInfluences::new(counts, list).expect("valid influences");
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.clone().to_script(), influences.clone());
    acacia_render3d::engine::skinned_mesh_set_morphs(&mut renderer, Arc::clone(&targets), ACTIVE.to_vec());
    let skin = Some((matrices.as_slice(), &influences));
    let expected = reference_vertices(&acacia_mesh::engine::surface_vertices(&mesh), &targets, &ACTIVE, skin);

    let actual = deform_renderer(&gpu, mesh, &renderer);

    assert_vertices_close(&actual, &expected, "morphed then skinned");
}

fn influence(joint: u16, weight: f32) -> SkinInfluence {
    SkinInfluence { joint, weight }
}

/// Six joints, each turning, scaling and moving the mesh its own way.
fn six_joint_matrices() -> Vec<Mat4> {
    (0..6)
        .map(|joint| {
            let step = joint as f32;
            Mat4::from_scale_rotation_translation(
                Vec3::splat(1.0 + 0.05 * step),
                Quat::from_rotation_y(0.3 * step) * Quat::from_rotation_x(-0.15 * step),
                Vec3::new(0.1 * step, -0.05 * step, 0.05),
            )
        })
        .collect()
}

/// `vertex % 6 + 1` influences on each vertex, every joint weighted
/// differently, and one zero-weight influence on a joint no matrix holds.
fn six_joint_influences(vertex_count: usize) -> SkinInfluences {
    let mut counts = Vec::with_capacity(vertex_count);
    let mut list = Vec::new();
    for vertex in 0..vertex_count {
        let weighted = vertex % 6 + 1;
        counts.push(weighted as u8 + 1);
        list.extend(
            (0..weighted).map(|slot| influence(((vertex + slot) % 6) as u16, 1.0 + (slot * 3 + vertex) as f32 % 5.0)),
        );
        list.push(influence(40, 0.0));
    }
    SkinInfluences::new(counts, list).expect("valid influences")
}

#[test]
fn deform_kernel_blends_six_influences_per_vertex_like_the_cpu_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::cube_mesh();
    let count = mesh.vertex_count();
    let targets = wave_targets(count, 3, 0.2);
    let matrices = six_joint_matrices();
    let influences = six_joint_influences(count);
    assert_eq!(influences.max_per_vertex(), 7);
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.clone().to_script(), influences.clone());
    acacia_render3d::engine::skinned_mesh_set_morphs(&mut renderer, Arc::clone(&targets), ACTIVE.to_vec());
    let skin = Some((matrices.as_slice(), &influences));
    let expected = reference_vertices(&acacia_mesh::engine::surface_vertices(&mesh), &targets, &ACTIVE, skin);

    let actual = deform_renderer(&gpu, mesh, &renderer);

    assert_vertices_close(&actual, &expected, "six influences per vertex");
}

#[test]
fn deform_kernel_morphs_unskinned_renderers_like_the_cpu_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::cube_mesh();
    let targets = wave_targets(mesh.vertex_count(), 3, 0.2);
    let mut renderer = SkinnedMeshRenderer::default();
    acacia_render3d::engine::skinned_mesh_set_morphs(&mut renderer, Arc::clone(&targets), ACTIVE.to_vec());
    let expected = reference_vertices(&acacia_mesh::engine::surface_vertices(&mesh), &targets, &ACTIVE, None);

    let actual = deform_renderer(&gpu, mesh, &renderer);

    assert_vertices_close(&actual, &expected, "unskinned morph");
}

#[test]
fn new_morph_targets_keep_a_skinned_output_and_its_history() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = Arc::new(acacia_mesh::cube_mesh());
    let count = mesh.vertex_count();
    let mut buffers = BufferStore::new();
    let base = base_vertices(&gpu, &mut buffers, &mesh);
    let mut world = World::new();
    world.insert_resource(deformer_store(&gpu));
    let entity = Entity::new(1, 1);
    let matrices = [Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0))];
    let influences = SkinInfluences::new(vec![1; count], vec![influence(0, 1.0); count]).expect("valid influences");
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.to_vec().to_script(), influences.clone());
    let output = skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &mesh,
        None,
        &renderer,
        base,
    )
    .expect("skinned output");

    let targets = wave_targets(count, 3, 0.2);
    acacia_render3d::engine::skinned_mesh_set_morphs(&mut renderer, Arc::clone(&targets), ACTIVE.to_vec());
    let morphed = skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &mesh,
        None,
        &renderer,
        base,
    );

    assert_eq!(morphed, Some(output), "the output buffer stays");
    assert!(
        world
            .resource::<SkinnedMeshGpuStore>()
            .previous_vertices(entity)
            .is_some(),
        "the frame that adds targets still moves from the one before"
    );
    run_deformation(&gpu, &world, &mut buffers);
    let skin = Some((matrices.as_slice(), &influences));
    assert_vertices_close(
        &read_vertices(&gpu, &buffers, output, count),
        &reference_vertices(&acacia_mesh::engine::surface_vertices(&mesh), &targets, &ACTIVE, skin),
        "morphed after a skinned frame",
    );
}

#[test]
fn a_lod_level_deforms_as_its_source_vertices_and_starts_without_history() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut data = acacia_mesh::engine::mesh_into_data(grid_mesh(12, MeshVertexAttributes::PositionNormalUV));
    data.tangents = vec![[1.0, 0.0, 0.0, 1.0]; data.positions.len()];
    let mesh = Arc::new(acacia_mesh::engine::mesh_from_data(data));
    let count = mesh.vertex_count();
    let levels = acacia_mesh::generate_lods(&mesh, &acacia_mesh::LodGenConfig::default())
        .unwrap()
        .levels;
    let level = levels.first().expect("the grid simplifies");
    let level_mesh = Arc::new(level.mesh.clone());
    let sources = level.source_vertices.as_slice();
    assert!(level_mesh.vertex_count() < count);

    let targets = wave_targets(count, 3, 0.2);
    let matrices = six_joint_matrices();
    let influences = six_joint_influences(count);
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(matrices.clone().to_script(), influences.clone());
    acacia_render3d::engine::skinned_mesh_set_morphs(&mut renderer, Arc::clone(&targets), ACTIVE.to_vec());

    let mut buffers = BufferStore::new();
    let base = base_vertices(&gpu, &mut buffers, &mesh);
    let level_base = base_vertices(&gpu, &mut buffers, &level_mesh);
    let mut world = World::new();
    world.insert_resource(deformer_store(&gpu));
    let entity = Entity::new(1, 1);
    let previous = |world: &World| world.resource::<SkinnedMeshGpuStore>().previous_vertices(entity);
    skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &mesh,
        None,
        &renderer,
        base,
    )
    .expect("base output");
    skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &mesh,
        None,
        &renderer,
        base,
    )
    .expect("base output");
    assert!(previous(&world).is_some(), "the base level moves from its last frame");

    let output = skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &level_mesh,
        Some(sources),
        &renderer,
        level_base,
    )
    .expect("level output");
    assert!(
        previous(&world).is_none(),
        "the base level's vertices are not the level's previous vertices"
    );

    run_deformation(&gpu, &world, &mut buffers);
    let skin = Some((matrices.as_slice(), &influences));
    let expected = reference_vertices(&acacia_mesh::engine::surface_vertices(&mesh), &targets, &ACTIVE, skin);
    let expected = sources
        .iter()
        .map(|&source| expected[source as usize])
        .collect::<Vec<_>>();
    assert_vertices_close(
        &read_vertices(&gpu, &buffers, output, level_mesh.vertex_count()),
        &expected,
        "a level deformed through its source vertices",
    );

    let output_again = skinned_frame(
        &gpu,
        &mut world,
        &mut buffers,
        entity,
        &mesh,
        &level_mesh,
        Some(sources),
        &renderer,
        level_base,
    );
    assert_eq!(output_again, Some(output), "the level keeps its output");
    assert!(previous(&world).is_some(), "the level moves from its own last frame");
}

#[test]
fn static_morph_keeps_one_buffer_and_redeforms_when_weights_change() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = Arc::new(acacia_mesh::cube_mesh());
    let base = acacia_mesh::engine::surface_vertices(&mesh);
    let targets = wave_targets(base.len(), 3, 0.2);
    let entity = Entity::new(1, 1);
    let mut buffers = BufferStore::new();
    let mut world = World::new();
    world.insert_resource(deformer_store(&gpu));
    let frame = |world: &mut World, buffers: &mut BufferStore, weights: &[MorphWeight]| {
        static_morph_frame(&gpu, world, buffers, entity, &mesh, &targets, weights)
    };

    let output = frame(&mut world, &mut buffers, &ACTIVE).expect("static morph output");
    run_deformation(&gpu, &world, &mut buffers);
    assert_vertices_close(
        &read_vertices(&gpu, &buffers, output, base.len()),
        &reference_vertices(&base, &targets, &ACTIVE, None),
        "first weights",
    );
    assert_eq!(frame(&mut world, &mut buffers, &ACTIVE), Some(output));

    let changed = [MorphWeight { target: 1, weight: 0.5 }];
    assert_eq!(frame(&mut world, &mut buffers, &changed), Some(output));
    run_deformation(&gpu, &world, &mut buffers);
    assert_vertices_close(
        &read_vertices(&gpu, &buffers, output, base.len()),
        &reference_vertices(&base, &targets, &changed, None),
        "changed weights",
    );

    let removed = world
        .resource_mut::<SkinnedMeshGpuStore>()
        .remove_static_morph(entity, &mut buffers);
    assert_eq!(removed, Some(output));
    assert!(buffers.get(output).is_err());
}

#[test]
fn surface_frame_rebuilds_position_only_normals_like_acacia_mesh() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = Arc::new(grid_mesh(8, MeshVertexAttributes::Position));
    let base = acacia_mesh::engine::surface_vertices(&mesh);
    let targets = wave_targets(base.len(), 3, 0.03);
    let (positions, _) = morphed_geometry(&base, &targets, &ACTIVE);
    let expected = acacia_mesh::engine::surface_vertices_for_geometry(&mesh, &positions, &[]);

    let actual = static_morph_vertices(&gpu, &mesh, &targets, &ACTIVE);

    assert_vertices_close(&actual, &expected, "position-only surface frame");
}

#[test]
fn surface_frame_generates_unauthored_tangents_like_acacia_mesh() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut mesh = grid_mesh(8, MeshVertexAttributes::PositionNormalUV);
    // The first vertices author tangents across the generated ones, with the
    // opposite handedness, and keep them; the rest are generated.
    acacia_mesh::engine::set_tangents(&mut mesh, vec![[0.0, 0.0, 1.0, 1.0]; 20]);
    let mesh = Arc::new(mesh);
    let base = acacia_mesh::engine::surface_vertices(&mesh);
    let targets = wave_targets(base.len(), 3, 0.03);
    let (positions, normals) = morphed_geometry(&base, &targets, &ACTIVE);
    let expected = acacia_mesh::engine::surface_vertices_for_geometry(&mesh, &positions, &normals);

    let actual = static_morph_vertices(&gpu, &mesh, &targets, &ACTIVE);

    assert_vertices_close(&actual, &expected, "generated tangents");
}

#[test]
fn morph_output_preserves_canonical_tangent_stream() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0]],
        uv_sets: vec![vec![[0.0, 0.0]]],
        colors: vec![acacia_core::Color::new(0.25, 0.5, 0.75, 1.0)],
        tangents: vec![[1.0, 0.0, 0.0, -1.0]],
        indices: vec![0],
        bounds: Aabb3D::ZERO,
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        lods: Vec::new(),
    });

    let bytes = single_target_morph(&gpu, mesh, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);

    assert_eq!(bytes.len() as u64, SURFACE_VERTEX_STRIDE);
    assert_eq!(read_f32(&bytes, 32), 0.25);
    assert_eq!(read_f32(&bytes, 48), 1.0);
    assert_eq!(read_f32(&bytes, 60), -1.0);
}

#[test]
fn position_normal_morph_output_uses_canonical_stride() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[1.0, 2.0, 3.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: Aabb3D::new(
            Vector3::from_array([1.0, 2.0, 3.0]),
            Vector3::from_array([1.0, 2.0, 3.0]),
        ),
        vertex_format: MeshVertexAttributes::PositionNormal,
        lods: Vec::new(),
    });

    let bytes = single_target_morph(&gpu, mesh, [2.0, -1.0, 0.5], [0.0, 0.0, 1.0]);

    assert_eq!(bytes.len() as u64, SURFACE_VERTEX_STRIDE);
    assert_eq!(read_f32(&bytes, 0), 3.0);
    assert_eq!(read_f32(&bytes, 4), 1.0);
    assert_eq!(read_f32(&bytes, 8), 3.5);
    let expected_normal_component = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(read_f32(&bytes, 12), 0.0);
    assert!((read_f32(&bytes, 16) - expected_normal_component).abs() < 1e-6);
    assert!((read_f32(&bytes, 20) - expected_normal_component).abs() < 1e-6);
    assert_eq!(read_f32(&bytes, 24), 0.0);
    assert_eq!(read_f32(&bytes, 28), 0.0);
}

/// The one-vertex `mesh` morphed by a single full-weight target, as bytes.
fn single_target_morph(gpu: &GpuDevice, mesh: Mesh, position_delta: [f32; 3], normal_delta: [f32; 3]) -> Vec<u8> {
    let targets = Arc::new(MorphTargetSet::new(Arc::new(DeltaTargets {
        vertex_count: 1,
        positions: vec![vec![position_delta]],
        normals: vec![vec![normal_delta]],
    })));
    let mesh = Arc::new(mesh);
    let mut buffers = BufferStore::new();
    let mut world = World::new();
    world.insert_resource(deformer_store(gpu));
    let weights = [MorphWeight { target: 0, weight: 1.0 }];
    let entity = Entity::new(1, 1);
    let output = static_morph_frame(gpu, &mut world, &mut buffers, entity, &mesh, &targets, &weights)
        .expect("static morph output");
    run_deformation(gpu, &world, &mut buffers);
    read_buffer_bytes(gpu, &buffers, output)
}

#[test]
fn static_morph_override_persists_until_its_weights_clear() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    eprintln!(
        "{}",
        acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line()
    );
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<MeshFilter>("MeshFilter");
    world.insert_resource(deformer_store(&gpu));
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(AssetServer::new());
    world.insert_resource(MeshVertexOverrideStore::new());
    world.insert_resource(SkinnedMorphSyncCache::default());

    let mesh = acacia_mesh::cube_mesh();
    let vertex_count = mesh.vertex_count();
    let entity = world.spawn();
    world.add_component(
        entity,
        MorphTargetRef {
            morphs: acacia_shader_test_support::loaded(acacia_animation3d::engine::morph_target_data_new(
                vertex_count as u32,
                vec![MorphTarget {
                    name: "Smile".to_string(),
                    default_weight: 0.0,
                    position_deltas: vec![[0.1, 0.0, 0.0]; vertex_count],
                    normal_deltas: vec![[0.0, 0.0, 0.0]; vertex_count],
                }],
            )),
        },
    );
    world.add_component(
        entity,
        MorphWeights {
            weights: vec![("Smile".to_string(), 1.0)],
        },
    );
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(acacia_shader_test_support::loaded(mesh)),
    );

    run_morph_sync(&mut world);
    let output = world
        .resource::<MeshVertexOverrideStore>()
        .get(entity)
        .expect("the morph output is published");
    assert!(world.resource::<BufferStore>().get(output).is_ok());

    run_morph_sync(&mut world);
    assert_eq!(
        world.resource::<MeshVertexOverrideStore>().get(entity),
        Some(output),
        "an unchanged morph keeps its published buffer"
    );
    world.get_component_mut::<MorphWeights>(entity).unwrap().weights[0].1 = 0.5;
    run_morph_sync(&mut world);
    assert_eq!(
        world.resource::<MeshVertexOverrideStore>().get(entity),
        Some(output),
        "a weight change deforms into the published buffer"
    );
    assert!(world.resource::<BufferStore>().get(output).is_ok());

    world.get_component_mut::<MorphWeights>(entity).unwrap().weights.clear();
    run_morph_sync(&mut world);
    assert!(world.resource::<MeshVertexOverrideStore>().get(entity).is_none());
    assert!(world.resource::<BufferStore>().get(output).is_err());
}

fn run_morph_sync(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::PreRender, sync_morph_targets_to_render);
    schedule.run_once(world);
}
