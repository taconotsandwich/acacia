use super::*;

#[test]
fn default_unlit_material_is_bindless_compatible() {
    assert!(is_bindless_material_compatible(&UnlitMaterial::default()));
}

#[test]
fn uv_rotation_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        uv_rotation: std::f32::consts::FRAC_PI_2,
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn authored_sampler_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        base_color_sampler: TextureSampler {
            wrap_v: acacia_core::TextureWrapMode::Clamp,
            ..Default::default()
        },
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn double_sided_material_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        double_sided: true,
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

#[test]
fn runtime_texture_is_not_bindless_compatible() {
    let material = UnlitMaterial {
        albedo_runtime_texture: Some(acacia_rhi::Handle::<acacia_gpu::RuntimeTexture>::PLACEHOLDER),
        ..Default::default()
    };

    assert!(!is_bindless_material_compatible(&material));
}

/// A world holding one visible mesh entity whose mesh is already on the GPU.
pub(crate) fn material_draw_world<M: crate::material::Material>(
    gpu: &acacia_gpu::GpuDevice,
    material: M,
) -> (World, Entity) {
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_mesh::{Mesh, primitives::plane_mesh};

    let mesh_handle = Handle::<Mesh>::new(AssetId::new());
    mesh_handle.set_loading();
    mesh_handle.set_loaded(plane_mesh());

    let mut buffers = BufferStore::new();
    let mut mesh_gpu_store = MeshGpuStore::new();
    mesh_gpu_store
        .get_or_upload(&mesh_handle, gpu, &mut buffers)
        .expect("plane mesh uploads");

    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<MeshFilter3D>("MeshFilter3D");
    world.register_component::<MeshRenderer3D>("MeshRenderer3D");

    let renderer = MeshRenderer3D::default();
    let material_id = renderer.material;
    let entity = world.spawn();
    world.add_component(entity, GlobalTransform3D::identity());
    world.add_component(
        entity,
        MeshFilter3D {
            mesh: mesh_handle,
            lod_meshes: Vec::new(),
        },
    );
    world.add_component(entity, renderer);

    let mut visibility = VisibilityBitset3D::new();
    visibility.set(entity.index(), true);
    let mut materials = MaterialStore::new();
    materials.insert(material_id, material);
    world.insert_resource(visibility);
    world.insert_resource(materials);
    world.insert_resource(mesh_gpu_store);
    world.insert_resource(MaterialBindGroupStore::new());
    (world, entity)
}

fn unlit_draw_world(gpu: &acacia_gpu::GpuDevice) -> (World, Entity) {
    material_draw_world(gpu, UnlitMaterial::default())
}

#[test]
fn vertex_overridden_entity_stays_on_legacy_unlit_path() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut world, entity) = unlit_draw_world(&gpu);

    let (inputs, entity_indices, any_unlit) = gather_live_unlit_draws(&world);
    assert!(any_unlit);
    assert_eq!(inputs.len(), 1);
    assert_eq!(entity_indices, vec![entity.index()]);

    let mut overrides = MeshVertexOverrideStore::new();
    overrides.insert(entity, GpuBufferId::PLACEHOLDER);
    world.insert_resource(overrides);

    let (inputs, entity_indices, any_unlit) = gather_live_unlit_draws(&world);
    assert!(any_unlit);
    assert!(inputs.is_empty());
    assert!(entity_indices.is_empty());
}

#[test]
fn disabled_mesh_renderer_is_not_gathered() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut world, entity) = unlit_draw_world(&gpu);
    world.set_component_enabled::<MeshRenderer3D>(entity, false);

    let (inputs, entity_indices, any_unlit) = gather_live_unlit_draws(&world);
    assert!(!any_unlit);
    assert!(inputs.is_empty());
    assert!(entity_indices.is_empty());
}

#[test]
fn build_gpu_driven_unlit_batches_clears_resources_when_disabled_or_without_gpu() {
    let seed = |world: &mut World| {
        world.insert_resource(UnlitGpuDrivenState {
            cull: MultiBatchCull {
                batch_count: 1,
                max_per_batch: 1,
            },
            max_instances: 64,
        });
        world.insert_resource(GpuDrivenDraw {
            enabled: true,
            batches: None,
        });
        world.insert_resource(BindlessDraw { enabled: true });
    };

    let mut world = World::new();
    seed(&mut world);
    world.insert_resource(GpuDrivenUnlitConfig { enabled: false });
    build_gpu_driven_unlit_batches(&mut world);
    assert!(world.get_resource::<UnlitGpuDrivenState>().is_none());
    assert!(world.get_resource::<GpuDrivenDraw>().is_none());
    assert!(world.get_resource::<BindlessDraw>().is_none());

    // Enabled config still clears stale resources when GPU buffers/device are absent.
    seed(&mut world);
    world.insert_resource(GpuDrivenUnlitConfig { enabled: true });
    build_gpu_driven_unlit_batches(&mut world);
    assert!(world.get_resource::<UnlitGpuDrivenState>().is_none());
    assert!(world.get_resource::<GpuDrivenDraw>().is_none());
    assert!(world.get_resource::<BindlessDraw>().is_none());
}

#[test]
fn build_batch_resources_and_draw_authored_command_handle_eligible_and_missing_inputs() {
    use acacia_core::AssetId;
    use acacia_gpu::{
        BindGroupStore, BufferPool, GpuBindGroupId, PipelineCache, SamplerCache, TexturePool, TextureStore,
    };
    use acacia_loader::Handle;
    use acacia_mesh::{Mesh, MeshVertexAttributes, primitives::plane_mesh};
    use acacia_render::graph::RenderGraph;
    use std::sync::{Arc, Mutex};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let mesh_handle = Handle::<Mesh>::new(AssetId::new());
    mesh_handle.set_loading();
    mesh_handle.set_loaded(plane_mesh());
    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut mesh_gpu_store = MeshGpuStore::new();
    let gpu_mesh = mesh_gpu_store
        .get_or_upload(&mesh_handle, &gpu, &mut buffers)
        .expect("plane mesh uploads")
        .clone();
    let white = crate::create_white_fallback_texture(&gpu, &mut textures);
    let white_view = textures.view(white).expect("white fallback view").clone();
    let bindless_layout = gpu
        .create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(
                crate::binding_layouts::bindless_entries(crate::bindless::DEFAULT_BINDLESS_CAPACITY).to_vec(),
            )
            .with_label("test_bindless_layout"),
        )
        .expect("bindless layout");

    assert!(build_batch_resources(&[], &gpu, &mut buffers, &textures, &white_view, &bindless_layout).is_none());

    let input = UnlitBatchInput {
        mesh_key: 1,
        gpu_mesh: gpu_mesh.clone(),
        bounds_center: [0.0; 3],
        bounds_radius: 1.0,
        model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        previous_model_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        material_key: 1,
        albedo_texture: None,
        params: MaterialParams::default(),
    };
    let built = build_batch_resources(&[input], &gpu, &mut buffers, &textures, &white_view, &bindless_layout)
        .expect("eligible unlit input builds batches");
    assert_eq!(built.batch_count, 1);
    assert_eq!(built.instances.len(), 1);
    assert_eq!(built.args.len(), 1);

    let mut bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    let empty_layout = bind_groups.create_layout(
        &gpu,
        &acacia_rhi::BindGroupLayoutDescriptor::new(Vec::new()).with_label("test_empty_layout"),
    );
    let dummy_bg_id = bind_groups
        .create_group(&gpu, empty_layout, &[], &buffers, &textures, &samplers)
        .expect("dummy bind group id");
    let dummy_bg = bind_groups.get_group(dummy_bg_id).expect("dummy bind group").clone();

    let output = textures.create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
        ),
    );
    let command = crate::draw::AuthoredDrawCommand {
        entity_index: 0,
        material_id: acacia_render3d::MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: MeshVertexAttributes::PositionNormalUv,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: glam::Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: 0,
        pipelines: Arc::from([]),
        phase: acacia_render::material::MaterialPassPhase::Opaque,
        indirect_args_offset: None,
        sort_key: crate::SortKey::default(),
        crossfade: false,
    };
    let encoded = Arc::new(Mutex::new(None));
    let recorded = Arc::clone(&encoded);
    let world = World::new();
    let mut graph = RenderGraph::new(4, 4);
    graph.import_texture("output", output);
    graph.add_pass("authored", |b| {
        b.write_to("output");
        b.set_execute_with_world(move |ctx, _world, res| {
            let pass = ctx.pass();
            let result = crate::features::project_material::draw_authored_command(
                pass, &command, res, &dummy_bg, &dummy_bg, &dummy_bg, None,
            );
            *recorded.lock().unwrap() = Some(result);
        });
    });
    graph.set_output("output");
    graph
        .execute_with_world(
            &gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut textures,
            &mut buffers,
            &PipelineCache::new(),
            &bind_groups,
            &SamplerCache::new(),
            &world,
        )
        .expect("graph executes");
    assert_eq!(*encoded.lock().unwrap(), Some(false));
}
