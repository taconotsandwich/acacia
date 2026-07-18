use super::*;

#[test]
fn create_and_get() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
    let tex = reg.get(h).unwrap();
    assert_eq!(tex.width, 4);
    assert_eq!(tex.height, 4);
    assert_eq!(tex.cpu_buffer.len(), 4 * 4 * 4);
}

#[test]
fn create_zero_size_fails() {
    let mut reg = Tex2DRegistry::new();
    assert!(reg.create(0, 4, RuntimeTextureFormat::RGBA8).is_none());
    assert!(reg.create(4, 0, RuntimeTextureFormat::RGBA8).is_none());
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn cpu_destroy_rejects_gpu_backed_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = Tex2DRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let gpu_texture = reg.ensure_gpu_texture(h, gpu, &mut textures).unwrap();
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();

    assert!(!reg.destroy(h));
    assert!(textures.view(gpu_texture).is_ok());
    assert!(reg.destroy_with_gpu_texture(h, &mut textures));
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    assert!(textures.view(gpu_texture).is_err());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = Tex2DRegistry::new();
    let h1 = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    reg.destroy(h1);
    let h2 = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
    // h1 is stale, h2 reuses the slot
    assert!(reg.get(h1).is_none());
    let tex2 = reg.get(h2).unwrap();
    assert_eq!(tex2.width, 4);
}

#[test]
fn set_get_pixel_rgba8() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
    assert!(reg.set_pixel(h, 1, 2, 1.0, 0.5, 0.0, 1.0));
    let px = reg.get_pixel(h, 1, 2).unwrap();
    assert!((px[0] - 1.0).abs() < 0.01);
    assert!((px[1] - 0.5).abs() < 0.01);
    assert!((px[2] - 0.0).abs() < 0.01);
    assert!((px[3] - 1.0).abs() < 0.01);
}

#[test]
fn set_get_pixel_r8() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::R8).unwrap();
    assert!(reg.set_pixel(h, 0, 0, 0.75, 0.0, 0.0, 0.0));
    let px = reg.get_pixel(h, 0, 0).unwrap();
    assert!((px[0] - 0.75).abs() < 0.01);
    assert_eq!(px[1], 0.0);
}

#[test]
fn set_get_pixel_r32f() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::R32F).unwrap();
    assert!(reg.set_pixel(h, 1, 1, 3.5, 0.0, 0.0, 0.0));
    let px = reg.get_pixel(h, 1, 1).unwrap();
    assert!((px[0] - 3.5).abs() < 1e-5);
}

#[test]
fn pixel_out_of_bounds() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    assert!(!reg.set_pixel(h, 2, 0, 1.0, 1.0, 1.0, 1.0));
    assert!(reg.get_pixel(h, 0, 2).is_none());
}

#[test]
fn set_pixels_roundtrip() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let data: Vec<u8> = (0..16).collect();
    assert!(reg.set_pixels(h, &data));
    let got = reg.get_pixels(h).unwrap();
    assert_eq!(got, &data[..]);
}

#[test]
fn set_pixels_wrong_length() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let data = vec![0u8; 8]; // too short
    assert!(!reg.set_pixels(h, &data));
}

#[test]
fn set_pixel_marks_dirty() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    assert!(!reg.get(h).unwrap().gpu_dirty);
    reg.set_pixel(h, 0, 0, 1.0, 0.0, 0.0, 1.0);
    assert!(reg.get(h).unwrap().gpu_dirty);
}

#[test]
fn rgb8_stores_as_rgba8_with_full_alpha() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(1, 1, RuntimeTextureFormat::RGB8).unwrap();
    reg.set_pixel(h, 0, 0, 0.5, 0.25, 0.75, 0.0); // alpha ignored
    let px = reg.get_pixel(h, 0, 0).unwrap();
    assert!((px[0] - 0.5).abs() < 0.01);
    assert!((px[1] - 0.25).abs() < 0.02);
    assert!((px[2] - 0.75).abs() < 0.01);
    assert_eq!(px[3], 1.0); // always 1.0 for RGB8
}

#[test]
fn f16_roundtrip() {
    let values = [0.0f32, 1.0, 0.5, -1.0, 65504.0];
    for &v in &values {
        let bytes = f16_to_bytes(v);
        let back = f16_from_bytes(&bytes);
        assert!(
            (back - v).abs() < 0.001 * v.abs().max(0.001),
            "f16 roundtrip failed for {v}: got {back}"
        );
    }
}

#[test]
fn handle_bits_roundtrip() {
    let mut reg = Tex2DRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let bits = h.to_bits();
    let h2: Handle<RuntimeTexture> = unsafe { Handle::from_bits(bits) };
    assert!(reg.get(h2).is_some());
}
