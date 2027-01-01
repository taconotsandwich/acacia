use super::*;

#[test]
fn create_and_get() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    let h = reg.create(512, 512, TextureFormat::Rgba8UnormSrgb).unwrap();
    let rt = reg.get(h).unwrap();
    assert_eq!(rt.width, 512);
    assert_eq!(rt.height, 512);
    assert_eq!(rt.format, TextureFormat::Rgba8UnormSrgb);
    assert_eq!(rt.state.sample_count, 1);
}

#[test]
fn create_zero_size_fails() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    assert!(reg.create(0, 512, TextureFormat::Rgba8UnormSrgb).is_none());
    assert!(reg.create(512, 0, TextureFormat::Rgba8UnormSrgb).is_none());
}

#[test]
fn create_rejects_a_side_past_the_default_limit_every_device_holds() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    let limit = GraphicsLimits::default().max_texture_dimension_2d;
    for (width, height) in [(limit + 1, 1), (1, limit + 1), (u32::MAX, u32::MAX)] {
        assert!(
            reg.create(width, height, TextureFormat::Rgba8UnormSrgb).is_none(),
            "{width}x{height}"
        );
    }
    assert_eq!(reg.targets.len(), 0);
    let h = reg.create(limit, 1, TextureFormat::Rgba8UnormSrgb).unwrap();
    assert_eq!(reg.get(h).map(|rt| rt.width), Some(limit));
}

#[test]
fn create_with_gpu_and_the_gpu_target_refuse_a_side_past_the_device_limit() {
    let fixture = crate::test_helpers::backend::Fixture::with_limits(GraphicsLimits {
        max_texture_dimension_2d: 64,
        ..GraphicsLimits::default()
    });
    let mut reg = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    for (width, height) in [(65, 1), (1, 65)] {
        assert!(
            reg.create_with_gpu(
                width,
                height,
                TextureFormat::Rgba8UnormSrgb,
                &fixture.gpu,
                &mut textures
            )
            .is_err(),
            "{width}x{height}"
        );
    }
    assert_eq!(reg.targets.len(), 0);

    let h = reg.create(65, 1, TextureFormat::Rgba8UnormSrgb).unwrap();
    assert!(reg.ensure_gpu_target(h, &fixture.gpu, &mut textures).is_none());
    assert!(reg.get(h).unwrap().state.color_texture.is_none());
}

#[test]
fn create_rejects_runtime_only_formats() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    for format in [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Rg8Unorm,
        TextureFormat::R8Unorm,
        TextureFormat::Rg16Float,
    ] {
        assert!(reg.create(64, 64, format).is_none(), "{format:?} should be rejected");
    }
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    let h = reg.create(256, 256, TextureFormat::Rgba8UnormSrgb).unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    let h1 = reg.create(64, 64, TextureFormat::Rgba8UnormSrgb).unwrap();
    reg.destroy(h1);
    let h2 = reg.create(128, 128, TextureFormat::Rgba16Float).unwrap();
    assert!(reg.get(h1).is_none());
    let rt2 = reg.get(h2).unwrap();
    assert_eq!(rt2.width, 128);
}

#[test]
fn handle_bits_roundtrip() {
    let mut reg = RuntimeRenderTextureRegistry::new();
    let h = reg.create(64, 64, TextureFormat::Rgba8UnormSrgb).unwrap();
    let bits = h.value();
    let h2: Handle<RuntimeRenderTextureEntry> = Handle::from_bits(bits).unwrap();
    assert!(reg.get(h2).is_some());
}

#[test]
fn create_with_gpu_allocates_and_destroy_releases_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg
        .create_with_gpu(64, 32, TextureFormat::Rgba8UnormSrgb, &gpu, &mut textures)
        .unwrap();
    let target = reg.ensure_gpu_target(h, &gpu, &mut textures).unwrap();
    assert_eq!(target.width, 64);
    assert_eq!(target.height, 32);
    assert_eq!(target.format, RhiTextureFormat::Rgba8UnormSrgb);
    assert_eq!(target.sample_count, 1);
    assert_eq!(textures.sample_count(target.color_texture).unwrap(), 1);
    assert!(textures.view(target.color_texture).is_ok());
    assert!(reg.destroy_with_gpu_textures(h, &mut textures));
    assert!(textures.view(target.color_texture).is_err());
}

#[test]
fn multisampled_render_texture_omits_the_copy_usages() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let handle = reg.create(64, 32, TextureFormat::Rgba8UnormSrgb).unwrap();
    reg.get_mut(handle).unwrap().state.sample_count = 4;

    let target = reg.ensure_gpu_target(handle, &gpu, &mut textures).unwrap();
    let usage = textures.usage(target.color_texture).unwrap();
    assert_eq!(textures.sample_count(target.color_texture).unwrap(), 4);
    assert!(usage.contains(TextureUsages::RENDER_ATTACHMENT));
    assert!(!usage.intersects(TextureUsages::COPY_SRC | TextureUsages::COPY_DST));

    assert!(reg.destroy_with_gpu_textures(handle, &mut textures));
}

#[test]
fn create_checked_refuses_bad_size_format_and_sample_count() {
    let limits = GraphicsLimits {
        max_texture_dimension_2d: 64,
        ..GraphicsLimits::default()
    };
    let mut reg = RuntimeRenderTextureRegistry::with_limits(limits);
    assert_eq!(
        reg.create_checked(0, 4, TextureFormat::Rgba8UnormSrgb, 1),
        Err(RuntimeRenderTextureError::ZeroSize { width: 0, height: 4 })
    );
    assert_eq!(
        reg.create_checked(4, 0, TextureFormat::Rgba8UnormSrgb, 1),
        Err(RuntimeRenderTextureError::ZeroSize { width: 4, height: 0 })
    );
    assert_eq!(
        reg.create_checked(4, 4, TextureFormat::Rgba8Unorm, 1),
        Err(RuntimeRenderTextureError::UnsupportedFormat {
            format: TextureFormat::Rgba8Unorm,
        })
    );
    assert_eq!(
        reg.create_checked(65, 4, TextureFormat::Rgba8UnormSrgb, 1),
        Err(RuntimeRenderTextureError::SideOverLimit {
            width: 65,
            height: 4,
            limit: 64,
        })
    );
    for sample_count in [0, 3, 5, 16] {
        assert_eq!(
            reg.create_checked(4, 4, TextureFormat::Rgba8UnormSrgb, sample_count),
            Err(RuntimeRenderTextureError::InvalidSampleCount { sample_count })
        );
    }
    assert_eq!(reg.targets.len(), 0);
    for sample_count in [1, 2, 4, 8] {
        let handle = reg
            .create_checked(4, 4, TextureFormat::Rgba8UnormSrgb, sample_count)
            .unwrap();
        assert_eq!(reg.get(handle).unwrap().state.sample_count, sample_count);
    }
}

#[test]
fn render_texture_formats_map_to_rhi_formats() {
    for (code, format, rhi_format) in [
        (0, TextureFormat::Rgba8UnormSrgb, RhiTextureFormat::Rgba8UnormSrgb),
        (1, TextureFormat::Rgba16Float, RhiTextureFormat::Rgba16Float),
        (2, TextureFormat::R32Float, RhiTextureFormat::R32Float),
        (3, TextureFormat::Rgba32Float, RhiTextureFormat::Rgba32Float),
        (4, TextureFormat::Rg11B10Ufloat, RhiTextureFormat::Rg11b10Ufloat),
        (5, TextureFormat::Rgba8Unorm, RhiTextureFormat::Rgba8Unorm),
        (6, TextureFormat::Rg8Unorm, RhiTextureFormat::Rg8Unorm),
        (7, TextureFormat::R8Unorm, RhiTextureFormat::R8Unorm),
        (8, TextureFormat::Rg16Float, RhiTextureFormat::Rg16Float),
        (9, TextureFormat::Depth32Float, RhiTextureFormat::Depth32Float),
        (10, TextureFormat::Depth24Plus, RhiTextureFormat::Depth24Plus),
        (
            11,
            TextureFormat::Depth24PlusStencil8,
            RhiTextureFormat::Depth24PlusStencil8,
        ),
    ] {
        assert_eq!(crate::engine::texture_format_from_u8(code), Some(format));
        assert_eq!(crate::engine::texture_format_to_rhi(format), rhi_format);
        assert_eq!(crate::engine::texture_format_from_rhi(rhi_format), Some(format));
    }
    assert_eq!(crate::engine::texture_format_from_u8(12), None);
    assert_eq!(crate::engine::texture_format_from_u8(255), None);
    assert_eq!(
        crate::engine::texture_format_from_rhi(RhiTextureFormat::Depth16Unorm),
        None
    );
}

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    let (width, height) = (1, 1);
    let errors = [
        RuntimeRenderTextureError::ZeroSize { width, height },
        RuntimeRenderTextureError::UnsupportedFormat {
            format: TextureFormat::Rgba8Unorm,
        },
        RuntimeRenderTextureError::SideOverLimit {
            width,
            height,
            limit: 1,
        },
        RuntimeRenderTextureError::InvalidSampleCount { sample_count: 3 },
        RuntimeRenderTextureError::InvalidHandle,
        RuntimeRenderTextureError::MissingResource("RuntimeRenderTextureRegistry"),
    ];
    assert_eq!(
        errors.map(crate::engine::runtime_render_texture_error_code),
        [0, 1, 2, 3, 4, 5]
    );
}
