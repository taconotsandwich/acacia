use super::*;

#[test]
fn create_and_get() {
    let mut reg = RenderTextureRegistry::new();
    let h = reg.create(512, 512, RenderTextureFormat::Default).unwrap();
    let rt = reg.get(h).unwrap();
    assert_eq!(rt.width, 512);
    assert_eq!(rt.height, 512);
    assert_eq!(rt.format, RenderTextureFormat::Default);
    assert_eq!(rt.sample_count, 1);
}

#[test]
fn create_zero_size_fails() {
    let mut reg = RenderTextureRegistry::new();
    assert!(reg.create(0, 512, RenderTextureFormat::Default).is_none());
    assert!(reg.create(512, 0, RenderTextureFormat::Default).is_none());
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = RenderTextureRegistry::new();
    let h = reg.create(256, 256, RenderTextureFormat::Default).unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = RenderTextureRegistry::new();
    let h1 = reg.create(64, 64, RenderTextureFormat::Default).unwrap();
    reg.destroy(h1);
    let h2 = reg
        .create(128, 128, RenderTextureFormat::RGBA16Float)
        .unwrap();
    assert!(reg.get(h1).is_none());
    let rt2 = reg.get(h2).unwrap();
    assert_eq!(rt2.width, 128);
}

#[test]
fn handle_bits_roundtrip() {
    let mut reg = RenderTextureRegistry::new();
    let h = reg.create(64, 64, RenderTextureFormat::Default).unwrap();
    let bits = h.to_bits();
    let h2: Handle<RenderTexture> = unsafe { Handle::from_bits(bits) };
    assert!(reg.get(h2).is_some());
}

#[test]
fn create_with_gpu_allocates_and_destroy_releases_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = RenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg
        .create_with_gpu(64, 32, RenderTextureFormat::Default, &gpu, &mut textures)
        .unwrap();
    let target = reg.ensure_gpu_target(h, &gpu, &mut textures).unwrap();
    assert_eq!(target.width, 64);
    assert_eq!(target.height, 32);
    assert_eq!(target.format, TextureFormat::Rgba8UnormSrgb);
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
    let mut reg = RenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let handle = reg.create(64, 32, RenderTextureFormat::Default).unwrap();
    reg.get_mut(handle).unwrap().sample_count = 4;

    let target = reg.ensure_gpu_target(handle, &gpu, &mut textures).unwrap();
    let usage = textures.usage(target.color_texture).unwrap();
    assert_eq!(textures.sample_count(target.color_texture).unwrap(), 4);
    assert!(usage.contains(TextureUsages::RENDER_ATTACHMENT));
    assert!(!usage.intersects(TextureUsages::COPY_SRC | TextureUsages::COPY_DST));

    assert!(reg.destroy_with_gpu_textures(handle, &mut textures));
}

#[test]
fn render_texture_formats_map_to_color_attachment_formats() {
    for (code, format, color) in [
        (
            0,
            RenderTextureFormat::Default,
            TextureFormat::Rgba8UnormSrgb,
        ),
        (
            1,
            RenderTextureFormat::RGBA16Float,
            TextureFormat::Rgba16Float,
        ),
        (2, RenderTextureFormat::R32Float, TextureFormat::R32Float),
        (
            3,
            RenderTextureFormat::RGBA32Float,
            TextureFormat::Rgba32Float,
        ),
        (
            4,
            RenderTextureFormat::RG11B10Ufloat,
            TextureFormat::Rg11b10Ufloat,
        ),
    ] {
        assert_eq!(RenderTextureFormat::from_u8(code), Some(format));
        assert_eq!(format.color_format(), color);
        assert_eq!(RenderTextureFormat::from_color_format(color), Some(format));
    }
    assert_eq!(RenderTextureFormat::from_u8(255), None);
    assert_eq!(
        RenderTextureFormat::from_color_format(TextureFormat::Depth32Float),
        None
    );
}
