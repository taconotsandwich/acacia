use super::*;
use crate::test_helpers::try_init_gpu;

fn test_desc() -> BufferDescriptor<'static> {
    BufferDescriptor {
        label: "pool_test",
        size: 256,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    }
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

    let desc1 = BufferDescriptor {
        label: "uniform",
        size: 256,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    };
    let h1 = pool.acquire(&mut buffers, &gpu, &desc1);
    pool.release(h1);

    let desc2 = BufferDescriptor {
        label: "storage",
        size: 256,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
    };
    let h2 = pool.acquire(&mut buffers, &gpu, &desc2);

    assert_ne!(h1, h2);
}

#[test]
fn different_sizes_separate_pools() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    let desc1 = BufferDescriptor {
        label: "small",
        size: 64,
        usage: BufferUsages::STORAGE,
    };
    let h1 = pool.acquire(&mut buffers, &gpu, &desc1);
    pool.release(h1);

    let desc2 = BufferDescriptor {
        label: "large",
        size: 4096,
        usage: BufferUsages::STORAGE,
    };
    let h2 = pool.acquire(&mut buffers, &gpu, &desc2);

    assert_ne!(h1, h2);
}
