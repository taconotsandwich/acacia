use super::*;
use crate::cloth_data::ClothParticle;
use acacia_ecs::{Phase, Schedule, World};
use acacia_mesh::{BoundingBox, VertexFormat};
use glam::Vec3;

#[test]
fn sync_system_adds_mesh_output_component() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![
                ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0),
                ClothParticle::new(Vec3::new(4.0, 5.0, 6.0), 1.0),
            ],
            ..Default::default()
        },
    );

    run_sync_system(&mut world);

    let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
    assert_eq!(output.positions(), &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
    assert!(output.is_dirty());
}

#[test]
fn sync_system_updates_existing_mesh_output() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
            ..Default::default()
        },
    );
    world.add_component(entity, ClothMeshOutput::default());

    world
        .get_component_mut::<ClothData>(entity)
        .unwrap()
        .particles[0]
        .position = Vec3::new(0.0, -1.0, 0.0);
    run_sync_system(&mut world);

    let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
    assert_eq!(output.positions(), &[[0.0, -1.0, 0.0]]);
    assert!(output.is_dirty());
}

#[test]
fn sync_system_removes_output_when_cloth_is_removed() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
            ..Default::default()
        },
    );
    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_some());

    world.remove_component::<ClothData>(entity);
    run_sync_system(&mut world);

    assert!(world.get_component::<ClothMeshOutput>(entity).is_none());
}

#[test]
fn gpu_upload_creates_vertex_buffer_and_clears_dirty() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    let entity = world.spawn();
    let mut buffers = BufferStore::new();
    let mut store = ClothMeshGpuStore::new();
    let mut output = ClothMeshOutput {
        positions: vec![[1.0, 2.0, 3.0]],
        vertex_bytes: build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &test_mesh()).unwrap(),
        dirty: true,
    };

    store.upload(entity, &mut output, &gpu, &mut buffers);

    let handle = store.get(entity).expect("GPU buffer should exist");
    assert!(buffers.get(handle).is_ok());
    assert!(!output.is_dirty());
}

#[test]
fn gpu_store_cleanup_destroys_stale_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    let entity = world.spawn();
    let mut buffers = BufferStore::new();
    let mut store = ClothMeshGpuStore::new();
    let mut output = ClothMeshOutput {
        positions: vec![[1.0, 2.0, 3.0]],
        vertex_bytes: build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &test_mesh()).unwrap(),
        dirty: true,
    };
    store.upload(entity, &mut output, &gpu, &mut buffers);
    let handle = store.get(entity).unwrap();

    let removed = store.cleanup_stale(&HashSet::new(), &mut buffers);

    assert_eq!(removed, 1);
    assert!(store.get(entity).is_none());
    assert!(buffers.get(handle).is_err());
}

#[test]
fn sync_system_skips_inactive_cloth_until_it_is_enabled() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0)],
            ..Default::default()
        },
    );
    world.set_active(entity, false);

    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_none());

    world.set_active(entity, true);
    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_some());
}

#[test]
fn gpu_upload_keeps_inactive_cloth_buffers_resident_without_uploading() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(ClothMeshGpuStore::new());
    world.insert_resource(MeshVertexOverrideStore::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0)],
            ..Default::default()
        },
    );
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    let mesh = acacia_loader::Handle::new(acacia_core::AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(test_mesh());
    world.add_component(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    let handle = world.resource::<ClothMeshGpuStore>().get(entity).unwrap();

    world.set_active(entity, false);
    world
        .get_component_mut::<ClothMeshOutput>(entity)
        .unwrap()
        .dirty = true;
    run_upload_system(&mut world);

    assert_eq!(
        world.resource::<ClothMeshGpuStore>().get(entity),
        Some(handle)
    );
    assert!(world.resource::<BufferStore>().get(handle).is_ok());
    assert!(
        world
            .get_component::<ClothMeshOutput>(entity)
            .unwrap()
            .is_dirty()
    );

    world.set_active(entity, true);
    run_upload_system(&mut world);
    assert!(
        !world
            .get_component::<ClothMeshOutput>(entity)
            .unwrap()
            .is_dirty()
    );
    assert_eq!(
        world.resource::<ClothMeshGpuStore>().get(entity),
        Some(handle)
    );

    world.despawn(entity);
    run_upload_system(&mut world);
    assert!(world.resource::<ClothMeshGpuStore>().get(entity).is_none());
    assert!(world.resource::<BufferStore>().get(handle).is_err());
}

#[test]
fn gpu_upload_drops_the_mesh_override_of_a_disabled_cloth() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());
    world.insert_resource(ClothMeshGpuStore::new());
    world.insert_resource(MeshVertexOverrideStore::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0)],
            ..Default::default()
        },
    );
    let mesh = acacia_loader::Handle::new(acacia_core::AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(test_mesh());
    world.add_component(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(
        world
            .resource::<MeshVertexOverrideStore>()
            .get(entity)
            .is_some()
    );

    assert!(world.set_component_enabled::<ClothData>(entity, false));
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(
        world
            .resource::<MeshVertexOverrideStore>()
            .get(entity)
            .is_none(),
        "a disabled cloth must leave its mesh undeformed"
    );

    assert!(world.set_component_enabled::<ClothData>(entity, true));
    run_sync_system(&mut world);
    run_upload_system(&mut world);
    assert!(
        world
            .resource::<MeshVertexOverrideStore>()
            .get(entity)
            .is_some()
    );
}

#[test]
fn cloth_vertex_bytes_always_match_pipeline_layout() {
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [0.0, 0.0, 0.0],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };

    let bytes = build_cloth_vertex_bytes(&[[1.0, 2.0, 3.0]], &mesh).unwrap();

    assert_eq!(bytes.len(), 72);
}

#[test]
fn cloth_vertex_bytes_rebuild_deformed_normal_and_tangent_frames() {
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let mesh = Mesh {
        positions: vec![[0.0; 3]; 3],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: uvs.clone(),
        uv_sets: vec![uvs, vec![[0.25, 0.75]; 3]],
        colors: vec![[0.25, 0.5, 0.75, 1.0]; 3],
        tangents: vec![[0.0, 1.0, 0.0, -1.0]; 3],
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0; 3],
            max: [1.0; 3],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    };
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    let bytes = build_cloth_vertex_bytes(&positions, &mesh).unwrap();

    assert_eq!(bytes.len(), 3 * 72);
    assert_eq!(read_f32(&bytes, 16), -1.0);
    assert_eq!(read_f32(&bytes, 32), 0.25);
    assert_eq!(read_f32(&bytes, 48), 1.0);
    assert_eq!(read_f32(&bytes, 60), 1.0);
    assert_eq!(read_f32(&bytes, 64), 0.25);
    assert_eq!(read_f32(&bytes, 68), 0.75);
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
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
    Mesh {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs, vec![[0.25, 0.75]; 3]],
        colors: Vec::new(),
        tangents: vec![[1.0, 0.0, 0.0, 1.0]],
        indices: vec![0],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [0.0, 0.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}
