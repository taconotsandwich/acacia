use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::buffer_store::{BufferDescriptor, BufferStore};
use crate::device::GpuDevice;
use crate::handle::BufferHandle;

#[derive(Hash, Eq, PartialEq, Clone)]
struct PoolKey {
    size: u64,
    usage: wgpu::BufferUsages,
}

struct PoolEntry {
    handle: BufferHandle,
    idle_frames: u32,
}

pub struct BufferPool {
    available: HashMap<PoolKey, Vec<PoolEntry>>,
    in_use: HashMap<BufferHandle, PoolKey>,
}

impl Resource for BufferPool {}

impl BufferPool {
    pub fn new() -> Self {
        Self {
            available: HashMap::new(),
            in_use: HashMap::new(),
        }
    }

    pub fn acquire(
        &mut self,
        buffers: &mut BufferStore,
        gpu: &GpuDevice,
        desc: &BufferDescriptor,
    ) -> BufferHandle {
        let key = PoolKey {
            size: desc.size,
            usage: desc.usage,
        };

        if let Some(entries) = self.available.get_mut(&key) {
            if let Some(entry) = entries.pop() {
                self.in_use.insert(entry.handle, key);
                return entry.handle;
            }
        }

        let handle = buffers.create(gpu, desc);
        self.in_use.insert(handle, key);
        handle
    }

    pub fn release(&mut self, handle: BufferHandle) {
        if let Some(key) = self.in_use.remove(&handle) {
            self.available.entry(key).or_default().push(PoolEntry {
                handle,
                idle_frames: 0,
            });
        }
    }

    pub fn evict_stale(&mut self, buffers: &mut BufferStore, max_idle_frames: u32) {
        for entries in self.available.values_mut() {
            let mut i = 0;
            while i < entries.len() {
                entries[i].idle_frames += 1;
                if entries[i].idle_frames > max_idle_frames {
                    let entry = entries.swap_remove(i);
                    let _ = buffers.destroy(entry.handle);
                } else {
                    i += 1;
                }
            }
        }
        self.available.retain(|_, entries| !entries.is_empty());
    }

    pub fn available_count(&self) -> usize {
        self.available.values().map(|v| v.len()).sum()
    }

    pub fn in_use_count(&self) -> usize {
        self.in_use.len()
    }
}

impl Default for BufferPool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::try_init_gpu;

    fn test_desc() -> BufferDescriptor<'static> {
        BufferDescriptor {
            label: "pool_test",
            size: 256,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        }
    }

    #[test]
    fn acquire_creates_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let mut pool = BufferPool::new();
        let handle = pool.acquire(&mut buffers, gpu, &test_desc());
        assert!(buffers.get(handle).is_ok());
        assert_eq!(pool.in_use_count(), 1);
    }

    #[test]
    fn release_returns_to_pool() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let mut pool = BufferPool::new();
        let handle = pool.acquire(&mut buffers, gpu, &test_desc());
        pool.release(handle);
        assert_eq!(pool.available_count(), 1);
        assert_eq!(pool.in_use_count(), 0);
    }

    #[test]
    fn reuse_released_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let mut pool = BufferPool::new();
        let h1 = pool.acquire(&mut buffers, gpu, &test_desc());
        pool.release(h1);
        let h2 = pool.acquire(&mut buffers, gpu, &test_desc());
        assert_eq!(h1, h2);
    }

    #[test]
    fn eviction_destroys_stale() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let mut pool = BufferPool::new();
        let handle = pool.acquire(&mut buffers, gpu, &test_desc());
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
        let handle = pool.acquire(&mut buffers, gpu, &test_desc());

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
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        };
        let h1 = pool.acquire(&mut buffers, gpu, &desc1);
        pool.release(h1);

        let desc2 = BufferDescriptor {
            label: "storage",
            size: 256,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        };
        let h2 = pool.acquire(&mut buffers, gpu, &desc2);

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
            usage: wgpu::BufferUsages::STORAGE,
        };
        let h1 = pool.acquire(&mut buffers, gpu, &desc1);
        pool.release(h1);

        let desc2 = BufferDescriptor {
            label: "large",
            size: 4096,
            usage: wgpu::BufferUsages::STORAGE,
        };
        let h2 = pool.acquire(&mut buffers, gpu, &desc2);

        assert_ne!(h1, h2);
    }
}
