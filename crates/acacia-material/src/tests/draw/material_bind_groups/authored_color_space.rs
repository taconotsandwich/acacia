use super::*;
use std::collections::BTreeSet;

use acacia_core::{AssetRef, TextureColorSpace};
use acacia_rhi::ShaderStages;
use acacia_shader::VariantKey;

use crate::material::AssetTextureSource;
use crate::project_material::{AuthoredMaterialAsset, AuthoredMaterialStore};
use acacia_render::material::{MATERIAL_SHADER_SCHEMA, MaterialInstanceTexture, MaterialShader, MaterialShaderRender};

/// An authored material whose texture slots all read `image`, each in its
/// listed colour space.
fn authored(image: &Handle<Texture>, color_spaces: &[TextureColorSpace]) -> AuthoredMaterialAsset {
    let texture = AssetRef::new(image.id());
    let textures = color_spaces
        .iter()
        .enumerate()
        .map(|(slot, color_space)| MaterialInstanceTexture {
            name: format!("map_{slot}"),
            binding: 2 * slot as u32 + 1,
            sampler_binding: 2 * slot as u32 + 2,
            color_space: *color_space,
            texture,
        })
        .collect();
    AuthoredMaterialAsset::new(
        Arc::new(acacia_render::engine::material_instance_from_data(
            acacia_render::engine::MaterialInstanceData {
                surface: None,
                shader: AssetRef::new(AssetId::new()),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: Vec::new(),
                textures,
            },
        )),
        Arc::new(MaterialShader {
            schema: MATERIAL_SHADER_SCHEMA,
            shader: AssetRef::new(AssetId::new()),
            abi_digest: [1; 32],
            interface_digest: [2; 32],
            descriptor_digest: [3; 32],
            uniform_size: 0,
            uniform_visibility: ShaderStages::empty(),
            properties: Vec::new(),
            samplers: Vec::new(),
            render: MaterialShaderRender::Passes { passes: Vec::new() },
        }),
        Arc::new(acacia_shader::engine::new_shader(VariantKey::new(
            "project://authored-color-space",
            BTreeSet::new(),
        ))),
        vec![Some(image.clone()); color_spaces.len()],
    )
}

#[test]
fn authored_textures_upload_and_remain_live_in_their_declared_colour_space() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let image = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&image));
    assert!(acacia_loader::engine::handle_set_loaded(
        &image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![128, 128, 255, 255], Vec::new()),
    ));
    let mut buffers = BufferStore::new();
    let mut groups = BindGroupStore::new();
    let mut textures = TextureStore::new();
    let mut samplers = SamplerCache::new();
    let white = crate::draw::material_texture_upload::upload_image_texture(
        &gpu,
        &mut textures,
        &image.get().unwrap(),
        TextureColorSpace::Srgb,
    )
    .unwrap();
    let mut store = MaterialBindGroupStore::new();
    let source = AssetTextureSource {
        asset: Some(&image),
        sampler: Default::default(),
    };
    let mut resolve = |store: &mut MaterialBindGroupStore, textures: &mut TextureStore, color_space| {
        store.resolve_authored_texture(source, color_space, &gpu, textures, &mut samplers, white)
    };
    let srgb = resolve(&mut store, &mut textures, TextureColorSpace::Srgb);
    let linear = resolve(&mut store, &mut textures, TextureColorSpace::Linear);
    assert!(srgb.ready && linear.ready);
    assert_ne!(srgb.texture, linear.texture);
    assert_eq!(
        textures.format(srgb.texture).unwrap(),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(
        textures.format(linear.texture).unwrap(),
        acacia_rhi::TextureFormat::Rgba8Unorm
    );
    let repeated = resolve(&mut store, &mut textures, TextureColorSpace::Linear);
    assert_eq!(repeated.texture, linear.texture);
    drop(resolve);

    use TextureColorSpace::{Linear, Srgb};
    let material = MaterialId(AssetId::new());
    let mut authored_store = AuthoredMaterialStore::new();
    authored_store.insert(material, authored(&image, &[Srgb, Linear]));
    store.cleanup_stale(
        &HashSet::from([material]),
        TextureUsers {
            materials: None,
            authored: Some(&authored_store),
            objects: None,
        },
        &mut buffers,
        &mut groups,
        &mut textures,
    );
    assert!(textures.view(srgb.texture).is_ok());
    assert!(textures.view(linear.texture).is_ok());

    // Declaring the second slot sRGB retires only the linear upload of the
    // same image.
    authored_store.insert(material, authored(&image, &[Srgb, Srgb]));
    store.cleanup_stale(
        &HashSet::from([material]),
        TextureUsers {
            materials: None,
            authored: Some(&authored_store),
            objects: None,
        },
        &mut buffers,
        &mut groups,
        &mut textures,
    );
    assert!(textures.view(srgb.texture).is_ok());
    assert!(textures.view(linear.texture).is_err());
}
