use super::*;
use acacia_image::ImageFormat;
use std::sync::Arc;

use crate::material::{MaterialTextureBindings, PbrTextureBindings, ResolvedTextureBinding};

fn resolved_binding(texture: TextureHandle, sampler: SamplerHandle) -> ResolvedTextureBinding {
    ResolvedTextureBinding {
        texture,
        sampler,
        asset_id: None,
        runtime_id: None,
        ready: false,
        version: 0,
    }
}

fn pbr_bindings(
    textures: [TextureHandle; 15],
    samplers: [SamplerHandle; 15],
) -> MaterialTextureBindings {
    let binding = |slot| resolved_binding(textures[slot], samplers[slot]);
    MaterialTextureBindings::Pbr(PbrTextureBindings {
        base: binding(0),
        normal: binding(1),
        metallic_roughness: binding(2),
        occlusion: binding(3),
        emissive: binding(4),
        alpha: binding(5),
        clearcoat: binding(6),
        clearcoat_roughness: binding(7),
        clearcoat_normal: binding(8),
        sheen_color: binding(9),
        sheen_roughness: binding(10),
        specular: binding(11),
        transmission: binding(12),
        thickness: binding(13),
        anisotropy: binding(14),
    })
}

fn pbr_signature(bindings: &MaterialTextureBindings) -> MaterialGpuSignature {
    MaterialGpuSignature::new(MaterialPipelineKind::Pbr, AlphaMode::Opaque, bindings, &[])
}

#[test]
fn loaded_texture_instance_identity_changes_only_on_reload() {
    let image = Handle::new(AssetId::new());
    assert!(image.set_loading());
    assert!(image.set_loaded(Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255, 255, 255, 255],
        mips: Vec::new(),
    }));

    let first = image.get().expect("loaded texture");
    let second_read = image.get().expect("same loaded texture");
    assert!(Arc::ptr_eq(&first, &second_read));

    assert!(image.reload_with(Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255, 255, 255, 255],
        mips: Vec::new(),
    }));
    let reloaded = image.get().expect("reloaded texture");
    assert!(!Arc::ptr_eq(&first, &reloaded));
}

#[test]
fn sampler_or_extension_texture_only_change_invalidates_same_id_cached_bind_group() {
    let first_sampler = unsafe { SamplerHandle::from_bits(1_u64 << 32) };
    let second_sampler = unsafe { SamplerHandle::from_bits((1_u64 << 32) | 1) };
    let first_texture = unsafe { TextureHandle::from_bits(1_u64 << 32) };
    let second_texture = unsafe { TextureHandle::from_bits((1_u64 << 32) | 1) };
    let initial_samplers = [first_sampler; 15];
    let initial_textures = [first_texture; 15];
    let initial_signature = pbr_signature(&pbr_bindings(initial_textures, initial_samplers));

    let material_id = MaterialId(AssetId::new());
    let bind_group = BindGroupHandle::PLACEHOLDER;
    let mut store = MaterialBindGroupStore::new();
    store.entries.insert(
        material_id,
        MaterialBindGroupEntry {
            buffer: BufferHandle::PLACEHOLDER,
            bind_group,
            signature: initial_signature,
        },
    );
    assert_eq!(
        store.cached_bind_group(material_id, &initial_signature),
        Some(bind_group)
    );

    let mut changed_samplers = initial_samplers;
    changed_samplers[6] = second_sampler;
    let changed_signature = pbr_signature(&pbr_bindings(initial_textures, changed_samplers));
    assert_eq!(
        store.cached_bind_group(material_id, &changed_signature),
        None,
        "a sampler-only material reload must rebuild the bind group"
    );

    let mut unused_shared_slot_change = initial_samplers;
    unused_shared_slot_change[12] = second_sampler;
    let normalized_signature =
        pbr_signature(&pbr_bindings(initial_textures, unused_shared_slot_change));
    assert_eq!(
        initial_signature, normalized_signature,
        "shared slots 11-14 must use slot 11's effective sampler identity"
    );

    let mut changed_textures = initial_textures;
    changed_textures[6] = second_texture;
    let changed_texture_signature =
        pbr_signature(&pbr_bindings(changed_textures, initial_samplers));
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
    changed_image.set_loading();
    assert!(changed_image.set_loaded(Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255, 255, 255, 255],
        mips: Vec::new(),
    }));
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
    store.textures.insert(
        MaterialTextureKey::new(missing_texture_id, UploadColorSpace::Srgb),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            source: Arc::new(Texture {
                width: 1,
                height: 1,
                format: ImageFormat::Rgba8,
                data: vec![255, 255, 255, 255],
                mips: Vec::new(),
            }),
            version: 1,
        },
    );
    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, UploadColorSpace::Linear),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            source: Arc::new((*current_image).clone()),
            version: 2,
        },
    );

    store.cleanup_stale(
        &HashSet::new(),
        Some(&materials),
        None,
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );

    assert!(store.textures.is_empty());

    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, UploadColorSpace::Linear),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            source: Arc::clone(&current_image),
            version: 3,
        },
    );
    store.cleanup_stale(
        &HashSet::new(),
        Some(&materials),
        None,
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );
    assert!(store.textures.contains_key(&MaterialTextureKey::new(
        changed_texture_id,
        UploadColorSpace::Linear,
    )));

    assert!(changed_image.reload_with(Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255, 255, 255, 255],
        mips: Vec::new(),
    }));
    store.cleanup_stale(
        &HashSet::new(),
        Some(&materials),
        None,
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
            UploadColorSpace::Srgb,
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        ),
        (
            ImageFormat::Rgba8,
            UploadColorSpace::Linear,
            acacia_gpu::api::TextureFormat::Rgba8Unorm,
        ),
        (
            ImageFormat::Bc7,
            UploadColorSpace::Srgb,
            acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb,
        ),
        (
            ImageFormat::Bc7,
            UploadColorSpace::Linear,
            acacia_gpu::api::TextureFormat::Bc7RgbaUnorm,
        ),
        (
            ImageFormat::Astc4x4,
            UploadColorSpace::Srgb,
            acacia_gpu::api::TextureFormat::Astc {
                block: acacia_gpu::api::AstcBlock::B4x4,
                channel: acacia_gpu::api::AstcChannel::UnormSrgb,
            },
        ),
        (
            ImageFormat::Astc4x4,
            UploadColorSpace::Linear,
            acacia_gpu::api::TextureFormat::Astc {
                block: acacia_gpu::api::AstcBlock::B4x4,
                channel: acacia_gpu::api::AstcChannel::Unorm,
            },
        ),
        (
            ImageFormat::Etc2,
            UploadColorSpace::Srgb,
            acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb,
        ),
        (
            ImageFormat::Etc2,
            UploadColorSpace::Linear,
            acacia_gpu::api::TextureFormat::Etc2Rgba8Unorm,
        ),
    ];

    for (image_format, color_space, expected) in cases {
        assert_eq!(image_wgpu_format(image_format, color_space), expected);
    }
}

#[test]
fn pipeline_texture_slots_select_expected_color_spaces() {
    let srgb = UploadColorSpace::Srgb;
    let linear = UploadColorSpace::Linear;
    let pbr = texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Pbr);
    assert_eq!(
        pbr,
        &[
            srgb, linear, linear, linear, srgb, linear, linear, linear, linear, srgb, linear, srgb,
            linear, linear, linear,
        ]
    );
    assert_eq!(
        image_wgpu_format(ImageFormat::Rgba8, pbr[0]),
        acacia_gpu::api::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(
        image_wgpu_format(ImageFormat::Rgba8, pbr[1]),
        acacia_gpu::api::TextureFormat::Rgba8Unorm
    );

    let stylized =
        texture_resolution::pipeline_texture_color_spaces(MaterialPipelineKind::Stylized);
    assert_eq!(
        stylized,
        &[srgb, linear, srgb, linear, srgb, linear, linear, linear]
    );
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
    let srgb_key = MaterialTextureKey::new(asset_id, UploadColorSpace::Srgb);
    let linear_key = MaterialTextureKey::new(asset_id, UploadColorSpace::Linear);
    let srgb_texture = unsafe { TextureHandle::from_bits(1_u64 << 32) };
    let linear_texture = unsafe { TextureHandle::from_bits((1_u64 << 32) | 1) };
    let source = Arc::new(Texture {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: vec![255, 255, 255, 255],
        mips: Vec::new(),
    });
    let mut store = MaterialBindGroupStore::new();
    store.textures.insert(
        srgb_key,
        MaterialTextureEntry {
            texture: srgb_texture,
            source: Arc::clone(&source),
            version: 1,
        },
    );
    store.textures.insert(
        linear_key,
        MaterialTextureEntry {
            texture: linear_texture,
            source,
            version: 2,
        },
    );

    assert_eq!(store.textures.len(), 2);
    assert_eq!(store.textures.get(&srgb_key).unwrap().texture, srgb_texture);
    assert_eq!(
        store.textures.get(&linear_key).unwrap().texture,
        linear_texture
    );
    assert_ne!(
        image_wgpu_format(ImageFormat::Rgba8, srgb_key.color_space),
        image_wgpu_format(ImageFormat::Rgba8, linear_key.color_space)
    );
}
