use super::*;
use acacia_core::{MaterialPipelineKind, TextureColorSpace};
use acacia_image::ImageFormat;
use std::sync::Arc;

use crate::material::{MaterialTextureBindings, PbrTextureBindings, ResolvedTextureBinding};

mod texture_lifetime;

fn resolved_binding(texture: GpuTextureId, sampler: GpuSamplerId) -> ResolvedTextureBinding {
    ResolvedTextureBinding {
        texture,
        sampler,
        ready: false,
    }
}

fn pbr_bindings(textures: [GpuTextureId; 10], samplers: [GpuSamplerId; 10]) -> MaterialTextureBindings {
    let binding = |slot| resolved_binding(textures[slot], samplers[slot]);
    MaterialTextureBindings::Pbr(PbrTextureBindings {
        base: binding(0),
        normal: binding(1),
        metallic_roughness: binding(2),
        emissive: binding(3),
        clearcoat: binding(4),
        clearcoat_normal: binding(5),
        sheen_color: binding(6),
        specular: binding(7),
        transmission: binding(8),
        anisotropy: binding(9),
    })
}

fn pbr_signature(bindings: &MaterialTextureBindings) -> MaterialGpuSignature {
    MaterialGpuSignature::new(MaterialPipelineKind::Pbr, AlphaMode::Opaque, bindings, &[])
}

#[test]
fn loaded_texture_instance_identity_changes_only_on_reload() {
    let image = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&image));
    assert!(acacia_loader::engine::handle_set_loaded(
        &image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![255, 255, 255, 255], Vec::new())
    ));

    let first = image.get().expect("loaded texture");
    let second_read = image.get().expect("same loaded texture");
    assert!(Arc::ptr_eq(&first, &second_read));

    assert!(acacia_loader::engine::handle_reload_with(
        &image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![255, 255, 255, 255], Vec::new())
    ));
    let reloaded = image.get().expect("reloaded texture");
    assert!(!Arc::ptr_eq(&first, &reloaded));
}

#[test]
fn sampler_or_extension_texture_only_change_invalidates_same_id_cached_bind_group() {
    let first_sampler = GpuSamplerId::from_bits(1_u64 << 32).unwrap();
    let second_sampler = GpuSamplerId::from_bits((1_u64 << 32) | 1).unwrap();
    let first_texture = GpuTextureId::from_bits(1_u64 << 32).unwrap();
    let second_texture = GpuTextureId::from_bits((1_u64 << 32) | 1).unwrap();
    let initial_samplers = [first_sampler; 10];
    let initial_textures = [first_texture; 10];
    let initial_gpu_signature = pbr_signature(&pbr_bindings(initial_textures, initial_samplers));

    let material_id = MaterialId(AssetId::new());
    let bind_group = GpuBindGroupId::PLACEHOLDER;
    let mut store = MaterialBindGroupStore::new();
    store.entries.insert(
        material_id,
        MaterialBindGroupEntry {
            buffer: Some(GpuBufferId::PLACEHOLDER),
            bind_group,
            layout: None,
            signature: MaterialBindGroupSignature::BuiltIn(initial_gpu_signature),
            last_used_frame: 0,
        },
    );
    let initial_signature = MaterialBindGroupSignature::BuiltIn(initial_gpu_signature);
    assert_eq!(
        store.cached_bind_group(material_id, &initial_signature),
        Some(bind_group)
    );

    let mut changed_samplers = initial_samplers;
    changed_samplers[2] = second_sampler;
    let changed_signature =
        MaterialBindGroupSignature::BuiltIn(pbr_signature(&pbr_bindings(initial_textures, changed_samplers)));
    assert_eq!(
        store.cached_bind_group(material_id, &changed_signature),
        None,
        "a sampler-only material reload must rebuild the bind group"
    );

    let mut unused_shared_slot_change = initial_samplers;
    unused_shared_slot_change[8] = second_sampler;
    let normalized_signature = pbr_signature(&pbr_bindings(initial_textures, unused_shared_slot_change));
    assert_eq!(
        initial_gpu_signature, normalized_signature,
        "shared map slots must use their effective sampler identity"
    );

    let mut changed_textures = initial_textures;
    changed_textures[6] = second_texture;
    let changed_texture_signature =
        MaterialBindGroupSignature::BuiltIn(pbr_signature(&pbr_bindings(changed_textures, initial_samplers)));
    assert_eq!(
        store.cached_bind_group(material_id, &changed_texture_signature),
        None,
        "an extension-texture-only material reload must rebuild the bind group"
    );
}

#[test]
fn cleanup_stale_tracks_current_material_texture_instances() {
    let missing_texture_id = AssetId::new();
    let changed_texture_id = AssetId::new();
    let changed_image = Handle::new(changed_texture_id);
    acacia_loader::engine::handle_set_loading(&changed_image);
    assert!(acacia_loader::engine::handle_set_loaded(
        &changed_image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![255, 255, 255, 255], Vec::new())
    ));
    let current_image = changed_image.get().expect("loaded texture");
    let material_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(
        material_id,
        crate::pbr::PbrMaterial {
            albedo_texture: Some(Handle::new(missing_texture_id)),
            normal_texture: Some(changed_image.clone()),
            ..Default::default()
        },
    );

    let mut store = MaterialBindGroupStore::new();
    let stale_image = Arc::new((*current_image).clone());
    store.textures.insert(
        MaterialTextureKey::new(missing_texture_id, TextureColorSpace::Srgb, &stale_image),
        MaterialTextureEntry {
            texture: GpuTextureId::PLACEHOLDER,
            _source: Arc::clone(&stale_image),
        },
    );
    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, TextureColorSpace::Linear, &stale_image),
        MaterialTextureEntry {
            texture: GpuTextureId::PLACEHOLDER,
            _source: stale_image,
        },
    );

    store.cleanup_stale(
        &HashSet::new(),
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );

    assert!(store.textures.is_empty());

    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, TextureColorSpace::Linear, &current_image),
        MaterialTextureEntry {
            texture: GpuTextureId::PLACEHOLDER,
            _source: Arc::clone(&current_image),
        },
    );
    store.cleanup_stale(
        &HashSet::new(),
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );
    assert!(store.textures.contains_key(&MaterialTextureKey::new(
        changed_texture_id,
        TextureColorSpace::Linear,
        &current_image,
    )));

    assert!(acacia_loader::engine::handle_reload_with(
        &changed_image,
        acacia_image::engine::texture_new(1, 1, ImageFormat::Rgba8, vec![255, 255, 255, 255], Vec::new())
    ));
    store.cleanup_stale(
        &HashSet::new(),
        TextureUsers {
            materials: Some(&materials),
            ..Default::default()
        },
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );
    assert!(store.textures.is_empty());
}

#[test]
fn image_formats_map_for_srgb_and_linear_uploads() {
    let cases = [
        (
            ImageFormat::Rgba8,
            TextureColorSpace::Srgb,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        ),
        (
            ImageFormat::Rgba8,
            TextureColorSpace::Linear,
            acacia_rhi::TextureFormat::Rgba8Unorm,
        ),
        (
            ImageFormat::Bc7,
            TextureColorSpace::Srgb,
            acacia_rhi::TextureFormat::Bc7RgbaUnormSrgb,
        ),
        (
            ImageFormat::Bc7,
            TextureColorSpace::Linear,
            acacia_rhi::TextureFormat::Bc7RgbaUnorm,
        ),
        (
            ImageFormat::Astc4x4,
            TextureColorSpace::Srgb,
            acacia_rhi::TextureFormat::Astc {
                block: acacia_rhi::AstcBlock::B4x4,
                channel: acacia_rhi::AstcChannel::UnormSrgb,
            },
        ),
        (
            ImageFormat::Astc4x4,
            TextureColorSpace::Linear,
            acacia_rhi::TextureFormat::Astc {
                block: acacia_rhi::AstcBlock::B4x4,
                channel: acacia_rhi::AstcChannel::Unorm,
            },
        ),
        (
            ImageFormat::Etc2,
            TextureColorSpace::Srgb,
            acacia_rhi::TextureFormat::Etc2Rgba8UnormSrgb,
        ),
        (
            ImageFormat::Etc2,
            TextureColorSpace::Linear,
            acacia_rhi::TextureFormat::Etc2Rgba8Unorm,
        ),
    ];

    for (image_format, color_space, expected) in cases {
        assert_eq!(
            acacia_render::texture_upload::image_texture_format(image_format, color_space),
            expected
        );
    }
}

#[test]
fn pipeline_texture_slots_select_expected_color_spaces() {
    let srgb = TextureColorSpace::Srgb;
    let linear = TextureColorSpace::Linear;
    let pbr = texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Pbr);
    assert_eq!(
        pbr,
        &[srgb, linear, linear, srgb, linear, linear, srgb, srgb, linear, linear,]
    );
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, pbr[0]),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, pbr[1]),
        acacia_rhi::TextureFormat::Rgba8Unorm
    );

    let stylized = texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Stylized);
    assert_eq!(stylized, &[srgb, linear, srgb, linear, srgb, linear, linear, linear]);
    assert_eq!(
        texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Unlit),
        &[srgb]
    );
    assert_eq!(
        texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Lit),
        &[srgb]
    );
}

#[test]
fn texture_cache_distinguishes_color_spaces_for_same_asset() {
    let asset_id = AssetId::new();
    let srgb_texture = GpuTextureId::from_bits(1_u64 << 32).unwrap();
    let linear_texture = GpuTextureId::from_bits((1_u64 << 32) | 1).unwrap();
    let source = Arc::new(acacia_image::engine::texture_new(
        1,
        1,
        ImageFormat::Rgba8,
        vec![255, 255, 255, 255],
        Vec::new(),
    ));
    let srgb_key = MaterialTextureKey::new(asset_id, TextureColorSpace::Srgb, &source);
    let linear_key = MaterialTextureKey::new(asset_id, TextureColorSpace::Linear, &source);
    let mut store = MaterialBindGroupStore::new();
    store.textures.insert(
        srgb_key,
        MaterialTextureEntry {
            texture: srgb_texture,
            _source: Arc::clone(&source),
        },
    );
    store.textures.insert(
        linear_key,
        MaterialTextureEntry {
            texture: linear_texture,
            _source: source,
        },
    );

    assert_eq!(store.textures.len(), 2);
    assert_eq!(store.textures.get(&srgb_key).unwrap().texture, srgb_texture);
    assert_eq!(store.textures.get(&linear_key).unwrap().texture, linear_texture);
    assert_ne!(
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, srgb_key.color_space),
        acacia_render::texture_upload::image_texture_format(ImageFormat::Rgba8, linear_key.color_space)
    );
}
