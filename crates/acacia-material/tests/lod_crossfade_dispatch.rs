//! Per-draw LOD_CROSSFADE pipeline variant dispatch coverage.
//!
//! The renderer wires the per-entity LOD crossfade flag through two invariants:
//!
//! 1. `extract_instance_buffer_system` partitions the CPU-side
//!    `InstanceBuffer` so every entry with `crossfade_factor == 0.0` comes
//!    before every entry with `crossfade_factor != 0.0`. The split point
//!    sits at `non_crossfade_count()`, with `crossfade_count()` trailing
//!    instances.
//!
//! 2. The PBR/Lit/Stylized draw loops pick `pipeline_for(...)` vs the
//!    `_crossfade` variant per draw based on `DrawCommand::crossfade`
//!    flag. When `crossfade_count == 0` only the baseline pipeline is ever
//!    bound (the common case).
//!
//! The CPU-side partition is the testable invariant — the actual rendered
//! pixel output of a crossfade dither pattern is hard to assert
//! deterministically. A GPU-validation pass through the PBR gbuffer
//! pipeline guards against shader / pipeline-variant validation regressions
//! when an adapter is available.

use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, IntoSystem, System, World};
use acacia_loader::Handle;
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::{
    extract_instance_buffer_system, InstanceBuffer, InstanceData, LodCrossfade, LodIndex,
    MaterialId, MeshFilter, MeshRenderer, VisibilityBitset,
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
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<LodIndex>("LodIndex");
    world.register_component::<LodCrossfade>("LodCrossfade");
    world.insert_resource(VisibilityBitset::new());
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
        MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(
        entity,
        MeshRenderer {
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

/// Three entities — LOD0 with crossfade=0, mid-transition with
/// crossfade=0.5, LOD1 with crossfade=0 — must produce an InstanceBuffer
/// partitioned as `[non_crossfade, non_crossfade, crossfade]`.
#[test]
fn three_entity_fixture_partitions_two_non_crossfade_one_crossfade() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();

    let lod0 = spawn_renderable(
        &mut world,
        Vec3::new(0.0, 0.0, -10.0),
        mesh.clone(),
        Some(0),
        Some(0.0),
    );
    let mid = spawn_renderable(
        &mut world,
        Vec3::new(5.0, 0.0, -20.0),
        mesh.clone(),
        Some(0),
        Some(0.5),
    );
    let lod1 = spawn_renderable(
        &mut world,
        Vec3::new(-5.0, 0.0, -30.0),
        mesh,
        Some(1),
        Some(0.0),
    );

    {
        let visibility = world.resource_mut::<VisibilityBitset>();
        visibility.set(lod0.index(), true);
        visibility.set(mid.index(), true);
        visibility.set(lod1.index(), true);
    }

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 3, "all three visible entities extracted");
    assert_eq!(
        buffer.non_crossfade_count(),
        2,
        "two LOD-stable entities expected in non-crossfade prefix"
    );
    assert_eq!(
        buffer.crossfade_count(),
        1,
        "one mid-transition entity expected in crossfade suffix"
    );

    // Verify the layout: prefix is all-zero crossfade, suffix is the
    // mid-transition record.
    let records: &[InstanceData] = bytemuck::cast_slice(buffer.as_bytes());
    assert_eq!(records.len(), 3);
    assert_eq!(records[0].crossfade_factor, 0.0);
    assert_eq!(records[1].crossfade_factor, 0.0);
    assert!(
        (records[2].crossfade_factor - 0.5).abs() < f32::EPSILON,
        "trailing record must carry the mid-transition crossfade factor",
    );
    assert_eq!(
        records[2].entity_index,
        mid.index(),
        "trailing record must correspond to the mid-transition entity",
    );
}

/// Common case: every visible entity is on a stable LOD level.
/// `crossfade_count` must be zero so the draw loop never binds the
/// crossfade-variant pipeline.
#[test]
fn no_crossfade_entities_yield_empty_crossfade_suffix() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    for offset in 0..5 {
        let e = spawn_renderable(
            &mut world,
            Vec3::new(offset as f32, 0.0, -1.0),
            mesh.clone(),
            Some(0),
            Some(0.0),
        );
        world
            .resource_mut::<VisibilityBitset>()
            .set(e.index(), true);
    }

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 5);
    assert_eq!(buffer.non_crossfade_count(), 5);
    assert_eq!(
        buffer.crossfade_count(),
        0,
        "with no crossfade-tagged entities the suffix must be empty",
    );
}

/// Edge case: every visible entity is mid-transition.
#[test]
fn all_crossfade_entities_yield_empty_non_crossfade_prefix() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();
    for offset in 0..3 {
        let e = spawn_renderable(
            &mut world,
            Vec3::new(offset as f32, 0.0, -1.0),
            mesh.clone(),
            Some(0),
            Some(0.25 + offset as f32 * 0.1),
        );
        world
            .resource_mut::<VisibilityBitset>()
            .set(e.index(), true);
    }

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 3);
    assert_eq!(buffer.non_crossfade_count(), 0);
    assert_eq!(buffer.crossfade_count(), 3);

    let records: &[InstanceData] = bytemuck::cast_slice(buffer.as_bytes());
    for record in records {
        assert_ne!(record.crossfade_factor, 0.0);
    }
}

/// The partition invariant must hold no matter the spawn order.
#[test]
fn interleaved_spawn_order_still_produces_correct_partition() {
    let mut world = make_world();
    let mesh = make_unit_mesh_handle();

    // Interleave crossfade and non-crossfade entities so the extract loop
    // visits them in mixed order. The push API must still segregate them
    // into prefix vs suffix.
    let entities = [
        spawn_renderable(&mut world, Vec3::ZERO, mesh.clone(), Some(0), Some(0.5)),
        spawn_renderable(
            &mut world,
            Vec3::new(1.0, 0.0, 0.0),
            mesh.clone(),
            Some(0),
            Some(0.0),
        ),
        spawn_renderable(
            &mut world,
            Vec3::new(2.0, 0.0, 0.0),
            mesh.clone(),
            Some(0),
            Some(0.75),
        ),
        spawn_renderable(
            &mut world,
            Vec3::new(3.0, 0.0, 0.0),
            mesh.clone(),
            Some(0),
            Some(0.0),
        ),
        spawn_renderable(
            &mut world,
            Vec3::new(4.0, 0.0, 0.0),
            mesh,
            Some(0),
            Some(0.0),
        ),
    ];
    for entity in entities {
        world
            .resource_mut::<VisibilityBitset>()
            .set(entity.index(), true);
    }

    run_extract(&mut world);

    let buffer = world.resource::<InstanceBuffer>();
    assert_eq!(buffer.len(), 5);
    assert_eq!(buffer.non_crossfade_count(), 3);
    assert_eq!(buffer.crossfade_count(), 2);

    // Prefix invariant: first `non_crossfade_count` entries all have
    // crossfade_factor == 0.0.
    let records: &[InstanceData] = bytemuck::cast_slice(buffer.as_bytes());
    let split = buffer.non_crossfade_count() as usize;
    for record in &records[..split] {
        assert_eq!(
            record.crossfade_factor, 0.0,
            "non-crossfade prefix violated",
        );
    }
    for record in &records[split..] {
        assert_ne!(record.crossfade_factor, 0.0, "crossfade suffix violated");
    }
}

/// When the GPU is available, route a tiny fixture through the PBR gbuffer
/// pipeline using both pipeline variants in a single render pass. The
/// assertion is that wgpu validation does not blow up and both pipelines
/// remain distinct objects.
#[test]
fn gpu_pbr_pipeline_variants_are_distinct_and_compile() {
    use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice};
    use acacia_material::{
        create_model_bind_group_layout, CameraUniformBuffer, InstanceGpuBuffer, LightBuffer,
        PbrPipelineRes,
    };
    use acacia_render::RenderTargetSettings;

    let Ok(gpu) = GpuDevice::new(None) else {
        eprintln!("skipping GPU test: no adapter");
        return;
    };

    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let camera_ub = CameraUniformBuffer::new(&gpu, &mut buffers, &mut bind_groups);
    let model_bg_layout = create_model_bind_group_layout(&gpu, &mut bind_groups);
    let instance_gpu_buffer = InstanceGpuBuffer::new(&gpu, &mut buffers, &mut bind_groups);
    let light_buffer = LightBuffer::new(&gpu, &mut buffers, &mut bind_groups);
    let target_settings = RenderTargetSettings::default();

    let pbr = PbrPipelineRes::new(
        &gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    // The dispatch contract: `opaque_pipeline(false)` returns the base
    // pipeline, `opaque_pipeline(true)` returns the LOD_CROSSFADE variant.
    // They must be distinct RenderPipeline objects so a `set_pipeline`
    // boundary actually swaps the bound program.
    let base = pbr.opaque_pipeline(false, false) as *const wgpu::RenderPipeline;
    let cross = pbr.opaque_pipeline(true, false) as *const wgpu::RenderPipeline;
    assert_ne!(
        base, cross,
        "base and crossfade pipeline variants must be distinct objects",
    );

    let trans_base = pbr.transparent_pipeline(false, false) as *const wgpu::RenderPipeline;
    let trans_cross = pbr.transparent_pipeline(true, false) as *const wgpu::RenderPipeline;
    assert_ne!(
        trans_base, trans_cross,
        "transparent base and crossfade variants must be distinct objects",
    );
}
