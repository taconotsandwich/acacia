use super::*;
use acacia_core::TextureColorSpace;
use acacia_image::ImageFormat;
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn reflected_textures_upload_and_remain_live_in_their_declared_colour_space() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let asset = AssetId::new();
    let image = Handle::new(asset);
    assert!(acacia_loader::engine::handle_set_loading(&image));
    assert!(acacia_loader::engine::handle_set_loaded(
        &image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![128, 128, 255, 255], Vec::new())
    ));
    let mut reflection = reflection(1);
    reflection.textures[0].default_asset = Some(asset);
    reflection.textures.push(ShaderGraphTexture {
        name: "normal".into(),
        property_type: ShaderGraphPropertyType::Texture2D,
        texture_binding: 3,
        sampler_binding: 4,
        default_asset: Some(asset),
        color_space: TextureColorSpace::Linear,
    });
    let graph_asset = AssetId::new();
    let material = |reflection: ShaderGraphReflection| {
        ShaderGraphMaterial::pending(
            graph_asset,
            AlphaMode::Opaque,
            false,
            crate::shader_graph::PendingShaderGraphMaterial {
                properties: Default::default(),
                textures: Default::default(),
            },
        )
        .resolve(
            Arc::new(reflection),
            HashMap::from([("albedo".into(), image.clone()), ("normal".into(), image.clone())]),
        )
        .unwrap()
    };
    let mut buffers = BufferStore::new();
    let mut groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let mut samplers = SamplerCache::new();
    let sampler = samplers.get_or_create(&gpu, &Default::default());
    let white = crate::draw::material_texture_upload::upload_image_texture(
        &gpu,
        &mut textures,
        &image.get().unwrap(),
        TextureColorSpace::Srgb,
    )
    .unwrap();
    let id = MaterialId(AssetId::new());
    let mut store = MaterialBindGroupStore::new();
    let mut materials = crate::MaterialStore::new();
    let live = HashSet::from([id]);
    let first = material(reflection.clone());
    let binding = store
        .get_or_update_reflected(
            id,
            &first,
            &gpu,
            &mut buffers,
            &mut groups,
            &mut textures,
            &samplers,
            white,
            sampler,
        )
        .unwrap();
    let source = image.get().unwrap();
    let srgb_key = MaterialTextureKey::new(asset, TextureColorSpace::Srgb, &source);
    let linear_key = MaterialTextureKey::new(asset, TextureColorSpace::Linear, &source);
    let srgb = store.textures[&srgb_key].texture;
    let linear = store.textures[&linear_key].texture;
    assert_ne!(srgb, linear);
    assert_eq!(
        textures.format(srgb).unwrap(),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(textures.format(linear).unwrap(), acacia_rhi::TextureFormat::Rgba8Unorm);
    let repeated = store
        .get_or_update_reflected(
            id,
            &first,
            &gpu,
            &mut buffers,
            &mut groups,
            &mut textures,
            &samplers,
            white,
            sampler,
        )
        .unwrap();
    assert_eq!(repeated.bind_group, binding.bind_group);
    materials.insert(id, first);
    store.cleanup_stale(&live, Some(&materials), None, &mut buffers, &mut groups, &mut textures);
    assert_eq!(store.textures[&linear_key].texture, linear);
    assert_eq!(store.textures[&srgb_key].texture, srgb);
    assert!(textures.view(linear).is_ok());
    assert!(textures.view(srgb).is_ok());

    // Changing only metadata must replace the binding and retire the unused
    // linear upload while keeping the sRGB copy of the same asset alive.
    reflection.textures[1].color_space = TextureColorSpace::Srgb;
    let changed = material(reflection);
    let replacement = store
        .get_or_update_reflected(
            id,
            &changed,
            &gpu,
            &mut buffers,
            &mut groups,
            &mut textures,
            &samplers,
            white,
            sampler,
        )
        .unwrap();
    assert_ne!(replacement.bind_group, binding.bind_group);
    assert_eq!(replacement.layout, binding.layout);
    materials.insert(id, changed);
    store.cleanup_stale(&live, Some(&materials), None, &mut buffers, &mut groups, &mut textures);
    assert!(!store.textures.contains_key(&linear_key));
    assert!(textures.view(linear).is_err());
    assert!(textures.view(srgb).is_ok());
}
