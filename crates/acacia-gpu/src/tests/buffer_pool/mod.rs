use super::*;
use crate::test_helpers::try_init_gpu;

fn test_desc() -> BufferDescriptor {
    BufferDescriptor::labeled("pool_test", 256, BufferUsages::UNIFORM | BufferUsages::COPY_DST)
}

#[test]
fn acquire_creates_buffer() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let handle = pool.acquire(&mut buffers, &gpu, &test_desc());
    assert!(buffers.get(handle).is_ok());
    assert_eq!(pool.in_use_count(), 1);
}

#[test]
fn release_returns_to_pool() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let handle = pool.acquire(&mut buffers, &gpu, &test_desc());
    pool.release(handle);
    assert_eq!(pool.available_count(), 1);
    assert_eq!(pool.in_use_count(), 0);
}

#[test]
fn reuse_released_buffer() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let h1 = pool.acquire(&mut buffers, &gpu, &test_desc());
    pool.release(h1);
    let h2 = pool.acquire(&mut buffers, &gpu, &test_desc());
    assert_eq!(h1, h2);
}

#[test]
fn eviction_destroys_stale() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let handle = pool.acquire(&mut buffers, &gpu, &test_desc());
    pool.release(handle);
    assert_eq!(pool.available_count(), 1);

    for _ in 0..4 {
        pool.evict_stale(&mut buffers, 3);
    }
    assert_eq!(pool.available_count(), 0);
    assert!(buffers.get(handle).is_err());
}

#[test]
fn in_use_not_evicted() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let handle = pool.acquire(&mut buffers, &gpu, &test_desc());

    for _ in 0..10 {
        pool.evict_stale(&mut buffers, 3);
    }

    assert!(buffers.get(handle).is_ok());
    assert_eq!(pool.in_use_count(), 1);
}

#[test]
fn different_usages_separate_pools() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    let desc1 = BufferDescriptor::labeled("uniform", 256, BufferUsages::UNIFORM | BufferUsages::COPY_DST);
    let h1 = pool.acquire(&mut buffers, &gpu, &desc1);
    pool.release(h1);

    let desc2 = BufferDescriptor::labeled("storage", 256, BufferUsages::STORAGE | BufferUsages::COPY_DST);
    let h2 = pool.acquire(&mut buffers, &gpu, &desc2);

    assert_ne!(h1, h2);
}

#[test]
fn different_sizes_separate_pools() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    let desc1 = BufferDescriptor::labeled("small", 64, BufferUsages::STORAGE);
    let h1 = pool.acquire(&mut buffers, &gpu, &desc1);
    pool.release(h1);

    let desc2 = BufferDescriptor::labeled("large", 4096, BufferUsages::STORAGE);
    let h2 = pool.acquire(&mut buffers, &gpu, &desc2);

    assert_ne!(h1, h2);
}

#[test]
fn alias_scope_reuses_retired_matching_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let desc = test_desc();

    let owned = {
        let mut scope = pool.alias_scope();
        let h1 = scope.acquire(&mut buffers, &gpu, &desc);
        scope.retire(h1);
        let h2 = scope.acquire(&mut buffers, &gpu, &desc);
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
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    let desc1 = BufferDescriptor::labeled("small", 256, BufferUsages::STORAGE | BufferUsages::COPY_DST);
    let desc2 = BufferDescriptor::labeled("large", 1024, BufferUsages::STORAGE | BufferUsages::COPY_DST);

    let owned = {
        let mut scope = pool.alias_scope();
        let h1 = scope.acquire(&mut buffers, &gpu, &desc1);
        scope.retire(h1);
        let h2 = scope.acquire(&mut buffers, &gpu, &desc2);
        assert_ne!(h1, h2);
        let h3 = scope.acquire(&mut buffers, &gpu, &desc1);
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
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();
    let desc = test_desc();

    let (a, b, owned_frame_1) = {
        let mut scope = pool.alias_scope();
        let a = scope.acquire(&mut buffers, &gpu, &desc);
        let b = scope.acquire(&mut buffers, &gpu, &desc);
        assert_ne!(a, b);
        scope.retire(a);
        let c = scope.acquire(&mut buffers, &gpu, &desc);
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
        let d = scope.acquire(&mut buffers, &gpu, &desc);
        let e = scope.acquire(&mut buffers, &gpu, &desc);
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
