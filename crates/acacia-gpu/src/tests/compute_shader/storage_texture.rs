fn storage_layout(name: &str, binding: u32, format: crate::TextureFormat) -> ComputeStorageTextureLayout {
    ComputeStorageTextureLayout {
        name: name.to_string(),
        binding,
        format,
    }
}

fn storage_metadata(
    bindings: &[u32],
    textures: Vec<ComputeTextureLayout>,
    storage_textures: Vec<ComputeStorageTextureLayout>,
) -> Result<ComputeShaderMetadata, ComputeShaderPackageError> {
    ComputeShaderMetadata::new(
        vec![kernel("main", [8, 8, 1], bindings)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        textures,
        storage_textures,
        0,
    )
}

#[test]
fn metadata_keeps_storage_textures_whose_format_every_backend_can_store() {
    for format in [
        crate::TextureFormat::Rgba8Unorm,
        crate::TextureFormat::Rgba16Float,
        crate::TextureFormat::R32Float,
        crate::TextureFormat::Rgba32Float,
    ] {
        let layouts = vec![storage_layout("image", 0, format)];
        let metadata = storage_metadata(&[0], Vec::new(), layouts.clone()).unwrap();
        assert_eq!(metadata.storage_textures(), layouts);
    }
}

#[test]
fn metadata_refuses_storage_textures_whose_format_not_every_backend_can_store() {
    for format in [
        crate::TextureFormat::Rgba8UnormSrgb,
        crate::TextureFormat::Rg11B10Ufloat,
        crate::TextureFormat::Rg8Unorm,
        crate::TextureFormat::R8Unorm,
        crate::TextureFormat::Rg16Float,
        crate::TextureFormat::Depth32Float,
    ] {
        assert_eq!(
            storage_metadata(&[0], Vec::new(), vec![storage_layout("image", 0, format)]),
            Err(ComputeShaderPackageError::UnsupportedStorageTextureFormat {
                name: "image".to_string(),
                format,
            })
        );
    }
}

#[test]
fn metadata_refuses_a_storage_texture_that_shares_a_name_or_binding() {
    let sampled = ComputeTextureLayout {
        name: "source".to_string(),
        binding: 0,
        sample_type: TextureSampleClass::Float,
    };
    let rgba16 = crate::TextureFormat::Rgba16Float;
    assert_eq!(
        storage_metadata(&[0, 1], vec![sampled.clone()], vec![storage_layout("source", 1, rgba16)]),
        Err(ComputeShaderPackageError::DuplicateName {
            name: "source".to_string()
        })
    );
    assert_eq!(
        storage_metadata(&[0], vec![sampled], vec![storage_layout("image", 0, rgba16)]),
        Err(ComputeShaderPackageError::DuplicateBinding { binding: 0 })
    );
    assert_eq!(
        storage_metadata(
            &[0],
            Vec::new(),
            vec![storage_layout("image", 0, rgba16), storage_layout("mask", 0, rgba16)]
        ),
        Err(ComputeShaderPackageError::DuplicateBinding { binding: 0 })
    );
}

#[test]
fn metadata_refuses_a_kernel_binding_no_layout_declares_beside_storage_textures() {
    let layouts = vec![storage_layout("image", 0, crate::TextureFormat::R32Float)];
    assert_eq!(
        storage_metadata(&[0, 1], Vec::new(), layouts),
        Err(ComputeShaderPackageError::UnknownKernelBinding {
            kernel: "main".to_string(),
            binding: 1,
        })
    );
}
