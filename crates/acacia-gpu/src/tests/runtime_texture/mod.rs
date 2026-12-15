use super::*;

#[test]
fn create_and_get() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
    let tex = reg.get(h).unwrap();
    assert_eq!(tex.width, 4);
    assert_eq!(tex.height, 4);
    assert_eq!(tex.cpu_buffer.len(), 4 * 4 * 4);
}

#[test]
fn create_zero_size_fails() {
    let mut reg = RuntimeTextureRegistry::new();
    assert!(reg.create(0, 4, RuntimeTextureFormat::RGBA8).is_none());
    assert!(reg.create(4, 0, RuntimeTextureFormat::RGBA8).is_none());
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn cpu_destroy_rejects_gpu_backed_texture() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = RuntimeTextureRegistry::new();
    let mut textures = TextureStore::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let gpu_texture = reg.ensure_gpu_texture(h, &gpu, &mut textures).unwrap();

    assert!(!reg.destroy(h));
    assert!(textures.view(gpu_texture).is_ok());
    assert!(reg.destroy_with_gpu_texture(h, &mut textures));
    assert!(textures.view(gpu_texture).is_err());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = RuntimeTextureRegistry::new();
    let h1 = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    reg.destroy(h1);
    let h2 = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
    // h1 is stale, h2 reuses the slot
    assert!(reg.get(h1).is_none());
    let tex2 = reg.get(h2).unwrap();
    assert_eq!(tex2.width, 4);
}

#[test]
fn handle_bits_roundtrip() {
    let mut reg = RuntimeTextureRegistry::new();
    let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
    let bits = h.to_bits();
    let h2: Handle<RuntimeTexture> = Handle::from_bits(bits).unwrap();
    assert!(reg.get(h2).is_some());
}

mod pixels;
