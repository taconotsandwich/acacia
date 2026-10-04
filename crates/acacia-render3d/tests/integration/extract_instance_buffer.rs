//! Integration tests for `extract_instance_buffer_system`.
//!
//! Exercises the CPU-side extract pass that walks visible renderable
//! entities and packs their `InstanceData` into the `InstanceBuffer` resource
//! consumed by GPU culling and PBR/Lit/Stylized binding work.

use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
use acacia_loader::Handle;
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render3d::{
    extract_instance_buffer_system, InstanceBuffer, LodCrossfade, LodIndex, MaterialId,
    MeshFilter3D, MeshRenderer3D, VisibilityBitset3D,
};
use glam::{Quat, Vec3};

fn make_unit_mesh_handle() -> Handle<Mesh> {
    let mesh = Mesh {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: Vec::new(),
        vertex_format: VertexFormat::Position,
        bounds: BoundingBox {
            min: [-1.0, -1.0, -1.0],
            max: [1.0, 1.0, 1.0],
        },
        lods: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(mesh);
    handle
}

fn make_world() -> World {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_enableable_component::<MeshRenderer3D>("MeshRenderer3D");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(VisibilityBitset3D::new());
    world.insert_resource(InstanceBuffer::new());
    world
}

fn spawn_renderable(
    world: &mut World,
    position: Vec3,
    mesh: Handle<Mesh>,
    lod: Option<u8>,
    crossfade: Option<f32>,
) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        GlobalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        entity,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(
        entity,
        MeshRenderer3D {
            material: MaterialId(AssetId::new()),
            ..Default::default()
        },
    );
    if let Some(level) = lod {
        world.add_component(entity, LodIndex(level));
    }
    if let Some(factor) = crossfade {
        world.add_component(entity, LodCrossfade(factor));
    }
    entity
}

fn run_extract(world: &mut World) {
    let mut system = extract_instance_buffer_system.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
}

#[test]
fn extracts_visible_entities_with_lod_fields() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    let entity_a = spawn_renderable(
        &mut world,
        Vec3::new(1.0, 2.0, 3.0),
        mesh.clone(),
        Some(0),
        Some(0.5),
    );
    let entity_b = spawn_renderable(
        &mut world,
        Vec3::new(-4.0, 0.0, 5.0),
        mesh,
        Some(1),
        Some(0.0),
    );

    {
        let visibility = world.resource_mut::<VisibilityBitset3D>();
        visibility.set(entity_a.index(), true);
        visibility.set(entity_b.index(), true);
    }

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 2, "both visible entities should be extracted");
    assert_eq!(
        buffer.as_bytes().len(),
        224,
        "two 112-byte records expected"
    );
}

#[test]
fn extract_populates_per_instance_fields() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    let entity = spawn_renderable(
        &mut world,
        Vec3::new(2.0, -1.0, 4.0),
        mesh,
        Some(2),
        Some(0.25),
    );
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(entity.index(), true);

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 1);
    let raw = buffer.as_bytes();
    let instance: &acacia_render3d::InstanceData = &bytemuck::cast_slice(raw)[0];

    assert_eq!(instance.entity_index, entity.index());
    assert_eq!(instance.lod_level, 2);
    assert!((instance.crossfade_factor - 0.25).abs() < f32::EPSILON);
    assert_eq!(instance.bounds_center, [2.0, -1.0, 4.0]);
    assert!((instance.bounds_radius - 3.0f32.sqrt()).abs() < 1e-5);
    let translation = [
        instance.model_matrix[3][0],
        instance.model_matrix[3][1],
        instance.model_matrix[3][2],
    ];
    assert_eq!(translation, [2.0, -1.0, 4.0]);
}

#[test]
fn invisible_entities_are_excluded() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    let visible = spawn_renderable(&mut world, Vec3::ZERO, mesh.clone(), Some(0), Some(0.0));
    let invisible = spawn_renderable(&mut world, Vec3::new(10.0, 0.0, 0.0), mesh, None, None);

    world
        .resource_mut::<VisibilityBitset3D>()
        .set(visible.index(), true);
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(invisible.index(), false);

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(
        buffer.len(),
        1,
        "only the visible entity should be extracted"
    );
    let instance: &acacia_render3d::InstanceData = &bytemuck::cast_slice(buffer.as_bytes())[0];
    assert_eq!(instance.entity_index, visible.index());
}

#[test]
fn entities_without_mesh_filter_are_excluded() {
    let mut world = make_world();
    let bare = world.spawn();
    world.add_component(bare, GlobalTransform3D::identity());
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(bare.index(), true);

    let mesh = make_unit_mesh_handle();
    let renderable = spawn_renderable(&mut world, Vec3::ZERO, mesh, Some(0), Some(0.0));
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(renderable.index(), true);

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(
        buffer.len(),
        1,
        "entity without MeshFilter must be excluded by the query"
    );
}

#[test]
fn missing_lod_components_default_to_zero() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    let entity = spawn_renderable(&mut world, Vec3::ZERO, mesh, None, None);
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(entity.index(), true);

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    let instance: &acacia_render3d::InstanceData = &bytemuck::cast_slice(buffer.as_bytes())[0];
    assert_eq!(instance.lod_level, 0);
    assert_eq!(instance.crossfade_factor, 0.0);
}

#[test]
fn buffer_is_cleared_between_frames() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    let a = spawn_renderable(&mut world, Vec3::ZERO, mesh.clone(), Some(0), Some(0.0));
    let b = spawn_renderable(
        &mut world,
        Vec3::new(3.0, 0.0, 0.0),
        mesh,
        Some(0),
        Some(0.0),
    );

    world
        .resource_mut::<VisibilityBitset3D>()
        .set(a.index(), true);
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(b.index(), true);
    run_extract(&mut world);
    assert_eq!(world.resource::<InstanceBuffer>().len(), 2);

    // Second frame: only `b` is visible. The buffer must be cleared first.
    {
        let visibility = world.resource_mut::<VisibilityBitset3D>();
        visibility.set(a.index(), false);
        visibility.set(b.index(), true);
    }
    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 1, "stale frame-1 instances must not linger");
    let instance: &acacia_render3d::InstanceData = &bytemuck::cast_slice(buffer.as_bytes())[0];
    assert_eq!(instance.entity_index, b.index());
}

#[test]
fn entities_with_unloaded_mesh_are_skipped() {
    let mut world = make_world();
    // No `set_loaded` -- handle stays in `Loading` state.
    let unloaded: Handle<Mesh> = Handle::new(AssetId::new());
    let entity = spawn_renderable(&mut world, Vec3::ZERO, unloaded, Some(0), Some(0.0));
    world
        .resource_mut::<VisibilityBitset3D>()
        .set(entity.index(), true);

    run_extract(&mut world);

    assert!(
        world.resource::<InstanceBuffer>().is_empty(),
        "entities whose mesh is not yet resident should be skipped"
    );
}
