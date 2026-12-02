use super::*;
use crate::test_helpers::try_init_gpu;
use acacia_rhi::{Extent3d, TextureUsages};

fn test_desc() -> TextureDescriptor {
    TextureDescriptor::new(
        Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
    )
    .with_label("pool_test")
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

#[test]
fn alias_scope_reuses_retired_matching_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let desc = test_desc();

    let owned = {
        let mut scope = pool.alias_scope();
        let h1 = scope.acquire(&mut textures, &gpu, &desc);
        scope.retire(h1);
        let h2 = scope.acquire(&mut textures, &gpu, &desc);
        assert_eq!(h1, h2);
        scope.finish()
    };

    assert_eq!(owned.len(), 1);
    assert_eq!(pool.in_use_count(), owned.len());
    assert_eq!(pool.available_count(), 0);

    for handle in owned {
        pool.release(handle);
    }
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 1);
}

#[test]
fn alias_scope_does_not_reuse_mismatched_descriptor() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let desc1 = test_desc();
    let mut desc2 = test_desc();
    desc2.format = TextureFormat::Rgba16Float;

    let owned = {
        let mut scope = pool.alias_scope();
        let h1 = scope.acquire(&mut textures, &gpu, &desc1);
        scope.retire(h1);
        let h2 = scope.acquire(&mut textures, &gpu, &desc2);
        assert_ne!(h1, h2);
        let h3 = scope.acquire(&mut textures, &gpu, &desc1);
        assert_eq!(h3, h1);
        scope.finish()
    };

    assert_eq!(owned.len(), 2);
    assert_eq!(pool.in_use_count(), owned.len());
    for handle in owned {
        pool.release(handle);
    }
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 2);
}

#[test]
fn alias_scope_leaves_handles_clean_across_frames() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let desc = test_desc();

    let (a, b, owned_frame_1) = {
        let mut scope = pool.alias_scope();
        let a = scope.acquire(&mut textures, &gpu, &desc);
        let b = scope.acquire(&mut textures, &gpu, &desc);
        assert_ne!(a, b);
        scope.retire(a);
        let c = scope.acquire(&mut textures, &gpu, &desc);
        assert_eq!(c, a);
        scope.retire(b);
        scope.retire(c);
        (a, b, scope.finish())
    };
    assert_eq!(owned_frame_1.len(), 2);
    assert_eq!(pool.in_use_count(), owned_frame_1.len());
    for handle in owned_frame_1 {
        pool.release(handle);
    }
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 2);

    let owned_frame_2 = {
        let mut scope = pool.alias_scope();
        let d = scope.acquire(&mut textures, &gpu, &desc);
        let e = scope.acquire(&mut textures, &gpu, &desc);
        assert_ne!(d, e);
        assert!(d == a || d == b);
        assert!(e == a || e == b);
        scope.finish()
    };
    assert_eq!(owned_frame_2.len(), 2);
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), owned_frame_2.len());
    for handle in owned_frame_2 {
        pool.release(handle);
    }
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 2);
}
