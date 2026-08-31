use super::*;
use acacia_image::ImageFormat;
use std::sync::Arc;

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
    let initial_samplers = [first_sampler; PBR_TEXTURE_SLOT_COUNT];
    let initial_signature = MaterialGpuSignature::new(
        MaterialPipelineKind::Pbr,
        AlphaMode::Opaque,
        None,
        None,
        false,
        0,
        &[],
    )
    .with_sampler_handles(initial_samplers);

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
    let changed_signature = MaterialGpuSignature::new(
        MaterialPipelineKind::Pbr,
        AlphaMode::Opaque,
        None,
        None,
        false,
        0,
        &[],
    )
    .with_sampler_handles(changed_samplers);
    assert_eq!(
        store.cached_bind_group(material_id, &changed_signature),
        None,
        "a sampler-only material reload must rebuild the bind group"
    );

    let mut unused_shared_slot_change = initial_samplers;
    unused_shared_slot_change[12] = second_sampler;
    let normalized_signature = MaterialGpuSignature::new(
        MaterialPipelineKind::Pbr,
        AlphaMode::Opaque,
        None,
        None,
        false,
        0,
        &[],
    )
    .with_sampler_handles(unused_shared_slot_change);
    assert_eq!(
        initial_signature, normalized_signature,
        "shared slots 11-14 must use slot 11's effective sampler identity"
    );

    let first_texture = unsafe { TextureHandle::from_bits(1_u64 << 32) };
    let second_texture = unsafe { TextureHandle::from_bits((1_u64 << 32) | 1) };
    let initial_texture_signature =
        initial_signature.with_texture_handles([first_texture; PBR_TEXTURE_SLOT_COUNT]);
    store
        .entries
        .get_mut(&material_id)
        .expect("cached material")
        .signature = initial_texture_signature;
    assert_eq!(
        store.cached_bind_group(material_id, &initial_texture_signature),
        Some(bind_group)
    );

    let mut changed_textures = [first_texture; PBR_TEXTURE_SLOT_COUNT];
    changed_textures[6] = second_texture;
    let changed_texture_signature = initial_signature.with_texture_handles(changed_textures);
    assert_eq!(
        store.cached_bind_group(material_id, &changed_texture_signature),
        None,
        "an extension-texture-only material reload must rebuild the bind group"
    );
}

#[test]
fn cleanup_stale_uses_all_current_material_image_signatures() {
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
    let current_signature = texture_signature(&changed_image.get().unwrap()).unwrap();
    let material_id = MaterialId(AssetId::new());
    let mut materials = MaterialStore::new();
    materials.insert(
        material_id,
        crate::pbr::PbrMaterial {
            albedo_texture: Some(Handle::new(missing_texture_id)),
            normal_texture: Some(changed_image),
            ..Default::default()
        },
    );

    let mut store = MaterialBindGroupStore::new();
    store.textures.insert(
        MaterialTextureKey::new(missing_texture_id, UploadColorSpace::Srgb),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            signature: MaterialTextureSignature {
                width: 1,
                height: 1,
                format: 0,
                data_hash: 1,
            },
            version: 1,
        },
    );
    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, UploadColorSpace::Linear),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            signature: MaterialTextureSignature {
                data_hash: current_signature.data_hash.wrapping_add(1),
                ..current_signature
            },
            version: 2,
        },
    );

    store.cleanup_stale(
        &HashSet::new(),
        Some(&materials),
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );

    assert!(store.textures.is_empty());

    store.textures.insert(
        MaterialTextureKey::new(changed_texture_id, UploadColorSpace::Linear),
        MaterialTextureEntry {
            texture: TextureHandle::PLACEHOLDER,
            signature: current_signature,
            version: 3,
        },
    );
    store.cleanup_stale(
        &HashSet::new(),
        Some(&materials),
        &mut BufferStore::new(),
        &mut BindGroupStore::new(),
        &mut TextureStore::new(),
    );
    assert!(store.textures.contains_key(&MaterialTextureKey::new(
        changed_texture_id,
        UploadColorSpace::Linear,
    )));
}

#[test]
fn texture_signature_includes_mip_data() {
    let mut image = Texture {
        width: 2,
        height: 2,
        format: ImageFormat::Rgba8,
        data: vec![255; 16],
        mips: vec![acacia_image::ImageMip {
            width: 1,
            height: 1,
            data: vec![128; 4],
        }],
    };

    let first = texture_signature(&image).expect("valid image");
    image.mips[0].data[0] = 64;
    let second = texture_signature(&image).expect("valid image");
    assert_ne!(first.data_hash, second.data_hash);
}

#[test]
fn texture_signature_rejects_incomplete_mip_data() {
    let image = Texture {
        width: 4,
        height: 4,
        format: ImageFormat::Bc7,
        data: vec![0; 16],
        mips: vec![acacia_image::ImageMip {
            width: 2,
            height: 2,
            data: vec![0; 15],
        }],
    };

    assert!(texture_signature(&image).is_none());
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
fn material_texture_slots_select_expected_color_spaces() {
    let srgb = UploadColorSpace::Srgb;
    let linear = UploadColorSpace::Linear;
    let pbr = material_texture_color_spaces(MaterialPipelineKind::Pbr);
    assert_eq!(
        *pbr,
        [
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

    let stylized = material_texture_color_spaces(MaterialPipelineKind::Stylized);
    assert_eq!(
        *stylized,
        [
            srgb, linear, srgb, linear, srgb, linear, linear, linear, linear, srgb, linear, srgb,
            linear, linear, linear,
        ]
    );
    assert_eq!(
        material_texture_color_spaces(MaterialPipelineKind::Unlit),
        pbr
    );
    assert_eq!(
        material_texture_color_spaces(MaterialPipelineKind::Lit),
        pbr
    );
}

#[test]
fn texture_cache_distinguishes_color_spaces_for_same_asset() {
    let asset_id = AssetId::new();
    let srgb_key = MaterialTextureKey::new(asset_id, UploadColorSpace::Srgb);
    let linear_key = MaterialTextureKey::new(asset_id, UploadColorSpace::Linear);
    let srgb_texture = unsafe { TextureHandle::from_bits(1_u64 << 32) };
    let linear_texture = unsafe { TextureHandle::from_bits((1_u64 << 32) | 1) };
    let signature = MaterialTextureSignature {
        width: 1,
        height: 1,
        format: 0,
        data_hash: 1,
    };
    let mut store = MaterialBindGroupStore::new();
    store.textures.insert(
        srgb_key,
        MaterialTextureEntry {
            texture: srgb_texture,
            signature,
            version: 1,
        },
    );
    store.textures.insert(
        linear_key,
        MaterialTextureEntry {
            texture: linear_texture,
            signature,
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
