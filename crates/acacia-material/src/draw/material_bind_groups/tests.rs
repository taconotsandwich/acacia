use super::*;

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
        missing_texture_id,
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
        changed_texture_id,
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
        changed_texture_id,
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
    assert!(store.textures.contains_key(&changed_texture_id));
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
fn compressed_image_formats_map_to_gpu_formats() {
    assert_eq!(
        image_wgpu_format(ImageFormat::Bc7),
        acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb
    );
    assert_eq!(
        image_wgpu_format(ImageFormat::Etc2),
        acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb
    );
    assert_eq!(
        image_wgpu_format(ImageFormat::Astc4x4),
        acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        }
    );
}
