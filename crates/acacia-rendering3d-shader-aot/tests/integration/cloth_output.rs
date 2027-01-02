//! Cloth drawn from its simulated positions: the upload system's buffer and
//! override lifetimes, and the vertices the surface-frame kernel rebuilds.

use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_cloth::engine::cloth_particles_mut;
use acacia_cloth::{
    Cloth, ClothMeshOutput, ClothParticle, cloth_mesh_output_sync_system, cloth_mesh_output_upload_system,
};
use acacia_core::{Aabb3D, Entity, Vector3};
use acacia_ecs::{Phase, Schedule, World};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice};
use acacia_mesh::{Mesh, MeshVertexAttributes, SURFACE_VERTEX_STRIDE};
use acacia_render3d::{MeshFilter, MeshVertexOverrideStore, SkinnedMeshGpuStore};
use glam::Vec3;

use crate::deform_harness::{deformer_store, read_buffer_bytes, read_f32, run_deformation};

#[test]
fn gpu_upload_creates_vertex_buffer_and_clears_dirty() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut world, entity) = cloth_world(gpu);
    run_sync_system(&mut world);
    assert!(is_dirty(&world, entity));

    run_upload_system(&mut world);

    let handle = position_stream(&world, entity).expect("GPU buffer should exist");
    assert!(world.resource::<BufferStore>().get(handle).is_ok());
    assert_eq!(override_of(&world, entity), Some(handle));
    assert!(!is_dirty(&world, entity));
}

#[test]
fn gpu_store_cleanup_destroys_stale_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let entity = Entity::new(1, 1);
    let mut buffers = BufferStore::new();
    let mut store = deformer_store(&gpu);
    let handle = store
        .prepare_position_stream(
            entity,
            Arc::new(test_mesh()),
            &[[1.0, 2.0, 3.0]],
            true,
            &gpu,
            &mut buffers,
            &mut FrameUploadBatch::new(),
        )
        .unwrap();

    let removed = store.retain_position_streams(&mut buffers, |_, _| false);

    assert_eq!(removed, 1);
    assert!(store.position_stream(entity).is_none());
    assert!(buffers.get(handle).is_err());
}

#[test]
fn gpu_upload_keeps_inactive_cloth_buffers_resident_without_uploading() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut world, entity) = cloth_world(gpu);
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    let handle = position_stream(&world, entity).unwrap();

    cloth_particles_mut(&mut world.get_component_mut::<Cloth>(entity).unwrap())[0].position = Vec3::new(1.0, 2.5, 3.0);
    run_sync_system(&mut world);
    world.set_active(entity, false);
    run_upload_system(&mut world);

    assert_eq!(position_stream(&world, entity), Some(handle));
    assert!(world.resource::<BufferStore>().get(handle).is_ok());
    assert!(is_dirty(&world, entity));
    assert!(override_of(&world, entity).is_none());

    world.set_active(entity, true);
    run_upload_system(&mut world);
    assert!(!is_dirty(&world, entity));
    assert_eq!(position_stream(&world, entity), Some(handle));

    world.despawn(entity);
    run_upload_system(&mut world);
    assert!(position_stream(&world, entity).is_none());
    assert!(world.resource::<BufferStore>().get(handle).is_err());
}

#[test]
fn gpu_upload_drops_the_mesh_override_of_a_disabled_cloth() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut world, entity) = cloth_world(gpu);
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(override_of(&world, entity).is_some());

    assert!(world.set_component_enabled::<Cloth>(entity, false));
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(
        override_of(&world, entity).is_none(),
        "a disabled cloth must leave its mesh undeformed"
    );

    assert!(world.set_component_enabled::<Cloth>(entity, true));
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(override_of(&world, entity).is_some());
}

#[test]
fn cloth_vertex_bytes_always_match_pipeline_layout() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: Aabb3D::ZERO,
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    });

    let bytes = rebuilt_vertex_bytes(&gpu, mesh, &[[1.0, 2.0, 3.0]]);

    assert_eq!(bytes.len() as u64, SURFACE_VERTEX_STRIDE);
    assert_eq!(
        [read_f32(&bytes, 0), read_f32(&bytes, 4), read_f32(&bytes, 8)],
        [1.0, 2.0, 3.0]
    );
}

#[test]
fn cloth_vertex_bytes_rebuild_deformed_normal_and_tangent_frames() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: uvs.clone(),
        uv_sets: vec![uvs, vec![[0.25, 0.75]; 3]],
        colors: vec![acacia_core::Color::new(0.25, 0.5, 0.75, 1.0); 3],
        tangents: vec![[0.0, 1.0, 0.0, -1.0]; 3],
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::ONE),
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        lods: Vec::new(),
    });
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    let bytes = rebuilt_vertex_bytes(&gpu, mesh, &positions);

    assert_eq!(bytes.len(), 3 * 72);
    assert_eq!(read_f32(&bytes, 16), -1.0);
    assert_eq!(read_f32(&bytes, 32), 0.25);
    assert_eq!(read_f32(&bytes, 48), 1.0);
    assert_eq!(read_f32(&bytes, 60), 1.0);
    assert_eq!(read_f32(&bytes, 64), 0.25);
    assert_eq!(read_f32(&bytes, 68), 0.75);
}

/// The vertex buffer the GPU rebuilds for `mesh` drawn at `positions`.
fn rebuilt_vertex_bytes(gpu: &GpuDevice, mesh: Mesh, positions: &[[f32; 3]]) -> Vec<u8> {
    let mut buffers = BufferStore::new();
    let mut world = World::new();
    world.insert_resource(deformer_store(gpu));
    let mut uploads = FrameUploadBatch::new();
    let output = world
        .resource_mut::<SkinnedMeshGpuStore>()
        .prepare_position_stream(
            Entity::new(1, 1),
            Arc::new(mesh),
            positions,
            true,
            gpu,
            &mut buffers,
            &mut uploads,
        )
        .expect("cloth vertices");
    uploads.submit(gpu).unwrap();
    run_deformation(gpu, &world, &mut buffers);
    read_buffer_bytes(gpu, &buffers, output)
}

/// A world with the cloth render resources and one single-particle cloth
/// drawing [`test_mesh`].
fn cloth_world(gpu: GpuDevice) -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Cloth>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    world.register_component::<MeshFilter>("MeshFilter");
    world.insert_resource(deformer_store(&gpu));
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(FrameUploadBatch::new());
    world.insert_resource(MeshVertexOverrideStore::new());
    let entity = world.spawn();
    let mut cloth = Cloth::default();
    *cloth_particles_mut(&mut cloth) = vec![ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0)];
    world.add_component(entity, cloth);
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(acacia_shader_test_support::loaded(test_mesh())),
    );
    (world, entity)
}

fn is_dirty(world: &World, entity: Entity) -> bool {
    world.get_component::<ClothMeshOutput>(entity).unwrap().is_dirty()
}

fn position_stream(world: &World, entity: Entity) -> Option<GpuBufferId> {
    world.resource::<SkinnedMeshGpuStore>().position_stream(entity)
}

fn override_of(world: &World, entity: Entity) -> Option<GpuBufferId> {
    world.resource::<MeshVertexOverrideStore>().get(entity)
}

fn run_sync_system(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::PreRender, cloth_mesh_output_sync_system);
    schedule.run_once(world);
}

fn run_upload_system(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::PreRender, cloth_mesh_output_upload_system);
    schedule.run_once(world);
}

fn test_mesh() -> Mesh {
    let uvs = vec![[0.5, 0.5]];
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs, vec![[0.25, 0.75]; 3]],
        colors: Vec::new(),
        tangents: vec![[1.0, 0.0, 0.0, 1.0]],
        indices: vec![0],
        bounds: Aabb3D::ZERO,
        vertex_format: MeshVertexAttributes::PositionNormalUV,
        lods: Vec::new(),
    })
}
