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
