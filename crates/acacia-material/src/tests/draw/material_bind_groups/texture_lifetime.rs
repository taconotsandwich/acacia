use super::*;
use crate::StylizedMaterial;

fn image(value: u8) -> Texture {
    acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![value, value, value, 255], Vec::new())
}

fn loaded_image(id: AssetId, value: u8) -> Handle<Texture> {
    let handle = Handle::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, image(value)));
    handle
}

#[test]
fn material_slots_keep_distinct_instances_of_the_same_texture_alive() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let mut samplers = SamplerCache::new();
    let layout = StylizedMaterial::bind_group_layout(&gpu, &mut bind_groups);
    let white = crate::draw::material_texture_upload::upload_image_texture(
        &gpu,
        &mut textures,
        &image(255),
        acacia_core::TextureColorSpace::Srgb,
    )
    .expect("white texture");
    let id = AssetId::new();
    let first = loaded_image(id, 80);
    let second = loaded_image(id, 160);
    let material_id = MaterialId(AssetId::new());
    let mut material = StylizedMaterial {
        albedo_texture: Some(first.clone()),
        shade_texture_asset: Some(second.clone()),
        ..Default::default()
    };
    let mut store = MaterialBindGroupStore::new();
    let mut upload = |store: &mut MaterialBindGroupStore, material: &StylizedMaterial, textures: &mut TextureStore| {
        store
            .get_or_update(
                material_id,
                material,
                None,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                textures,
                &mut samplers,
                layout,
                white,
            )
            .expect("both material slots bind valid GPU textures")
    };
    let initial_group = upload(&mut store, &material, &mut textures);
    let first_gpu = store.cached_base_texture(&first).expect("first upload");
    let second_gpu = store.cached_base_texture(&second).expect("second upload");
    assert_ne!(first_gpu, second_gpu);
    assert!(textures.view(first_gpu).is_ok());
    assert!(textures.view(second_gpu).is_ok());
    assert_eq!(upload(&mut store, &material, &mut textures), initial_group);
    drop(upload);

    let mut materials = MaterialStore::new();
    materials.insert(material_id, material.clone());
    let live = HashSet::from([material_id]);
    store.cleanup_stale(
        &live,
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    assert!(textures.view(first_gpu).is_ok());
    assert!(textures.view(second_gpu).is_ok());

    material.albedo_texture = None;
    materials.insert(material_id, material.clone());
    store.get_or_update(
        material_id,
        &material,
        None,
        &gpu,
        &mut buffers,
        &mut bind_groups,
        &mut textures,
        &mut samplers,
        layout,
        white,
    );
    store.cleanup_stale(
        &live,
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    assert!(textures.view(first_gpu).is_err());
    assert!(textures.view(second_gpu).is_ok());

    assert!(acacia_loader::engine::handle_reload_with(&second, image(200)));
    store.get_or_update(
        material_id,
        &material,
        None,
        &gpu,
        &mut buffers,
        &mut bind_groups,
        &mut textures,
        &mut samplers,
        layout,
        white,
    );
    let reloaded_gpu = store.cached_base_texture(&second).expect("reloaded upload");
    assert_ne!(second_gpu, reloaded_gpu);
    store.cleanup_stale(
        &live,
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut buffers,
        &mut bind_groups,
        &mut textures,
    );
    assert!(textures.view(second_gpu).is_err());
    assert!(textures.view(reloaded_gpu).is_ok());
}
