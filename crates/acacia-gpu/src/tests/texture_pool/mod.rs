use super::*;
use crate::test_helpers::try_init_gpu;
use crate::{Extent3d, TextureUsages};

fn test_desc() -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: "pool_test",
        size: Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    }
}

#[test]
fn acquire_creates_texture() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let handle = pool.acquire(&mut textures, &gpu, &test_desc());
    assert!(textures.view(handle).is_ok());
    assert_eq!(pool.in_use_count(), 1);
}

#[test]
fn release_returns_to_pool() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let handle = pool.acquire(&mut textures, &gpu, &test_desc());
    pool.release(handle);
    assert_eq!(pool.available_count(), 1);
    assert_eq!(pool.in_use_count(), 0);
}

#[test]
fn reuse_released_texture() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let h1 = pool.acquire(&mut textures, &gpu, &test_desc());
    pool.release(h1);
    let h2 = pool.acquire(&mut textures, &gpu, &test_desc());
    assert_eq!(h1, h2);
}

#[test]
fn eviction_destroys_stale() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let handle = pool.acquire(&mut textures, &gpu, &test_desc());
    pool.release(handle);
    assert_eq!(pool.available_count(), 1);

    for _ in 0..4 {
        pool.evict_stale(&mut textures, 3);
    }
    assert_eq!(pool.available_count(), 0);
    assert!(textures.view(handle).is_err());
}

#[test]
fn in_use_not_evicted() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let handle = pool.acquire(&mut textures, &gpu, &test_desc());

    for _ in 0..10 {
        pool.evict_stale(&mut textures, 3);
    }

    assert!(textures.view(handle).is_ok());
    assert_eq!(pool.in_use_count(), 1);
}

#[test]
fn different_formats_separate_pools() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let mut desc1 = test_desc();
    desc1.format = TextureFormat::Rgba8UnormSrgb;
    let h1 = pool.acquire(&mut textures, &gpu, &desc1);
    pool.release(h1);

    let mut desc2 = test_desc();
    desc2.format = TextureFormat::Rgba16Float;
    let h2 = pool.acquire(&mut textures, &gpu, &desc2);

    assert_ne!(h1, h2);
}

#[test]
fn different_usage_flags_separate_pools() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let mut desc1 = test_desc();
    desc1.format = TextureFormat::Rgba8Unorm;
    desc1.usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    let h1 = pool.acquire(&mut textures, &gpu, &desc1);
    pool.release(h1);

    let mut desc2 = test_desc();
    desc2.format = TextureFormat::Rgba8Unorm;
    desc2.usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    let h2 = pool.acquire(&mut textures, &gpu, &desc2);

    assert_ne!(h1, h2);
}
