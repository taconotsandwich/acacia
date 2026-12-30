use std::collections::HashMap;

use acacia_ecs::Resource;
use acacia_rhi::{BufferDescriptor, BufferUsages, MemoryIntent};

use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::handle::GpuBufferId;

#[derive(Hash, Eq, PartialEq, Clone)]
struct PoolKey {
    size: u64,
    usage: BufferUsages,
    memory: MemoryIntent,
}

impl PoolKey {
    fn from_descriptor(desc: &BufferDescriptor) -> Self {
        Self {
            size: desc.size,
            usage: desc.usage,
            memory: desc.memory,
        }
    }
}

struct PoolEntry {
    handle: GpuBufferId,
    idle_frames: u32,
}

pub struct BufferPool {
    available: HashMap<PoolKey, Vec<PoolEntry>>,
    in_use: HashMap<GpuBufferId, PoolKey>,
}

/// Intra-frame alias scope that reuses retired handles with matching
/// descriptors while keeping every physical handle checked out of
/// [`BufferPool`] until the scope is released.
pub struct BufferAliasScope<'a> {
    pool: &'a mut BufferPool,
    reusable: HashMap<PoolKey, Vec<GpuBufferId>>,
    owned: Vec<GpuBufferId>,
}

impl<'a> BufferAliasScope<'a> {
    pub fn acquire(&mut self, buffers: &mut BufferStore, gpu: &GpuDevice, desc: &BufferDescriptor) -> GpuBufferId {
        let key = PoolKey::from_descriptor(desc);
        if let Some(handles) = self.reusable.get_mut(&key)
            && let Some(handle) = handles.pop()
        {
            return handle;
        }
        let handle = self.pool.acquire_with_key(buffers, gpu, desc, key);
        self.owned.push(handle);
        handle
    }

    pub fn retire(&mut self, handle: GpuBufferId) {
        if let Some(key) = self.pool.in_use.get(&handle).cloned() {
            let handles = self.reusable.entry(key).or_default();
            debug_assert!(
                !handles.contains(&handle),
                "buffer handle {handle:?} retired twice in alias scope"
            );
            handles.push(handle);
        }
    }

    pub fn finish(self) -> Vec<GpuBufferId> {
        self.owned
    }
}

impl Resource for BufferPool {}

impl BufferPool {
    pub fn new() -> Self {
        Self {
            available: HashMap::new(),
            in_use: HashMap::new(),
        }
    }

    pub fn alias_scope(&mut self) -> BufferAliasScope<'_> {
        BufferAliasScope {
            pool: self,
            reusable: HashMap::new(),
            owned: Vec::new(),
        }
    }

    pub fn acquire(&mut self, buffers: &mut BufferStore, gpu: &GpuDevice, desc: &BufferDescriptor) -> GpuBufferId {
        self.acquire_with_key(buffers, gpu, desc, PoolKey::from_descriptor(desc))
    }

    fn acquire_with_key(
        &mut self,
        buffers: &mut BufferStore,
        gpu: &GpuDevice,
        desc: &BufferDescriptor,
        key: PoolKey,
    ) -> GpuBufferId {
        if let Some(entries) = self.available.get_mut(&key)
            && let Some(entry) = entries.pop()
        {
            self.in_use.insert(entry.handle, key);
            return entry.handle;
        }

        let handle = buffers.create(gpu, desc);
        self.in_use.insert(handle, key);
        handle
    }

    pub fn release(&mut self, handle: GpuBufferId) {
        if let Some(key) = self.in_use.remove(&handle) {
            self.available
                .entry(key)
                .or_default()
                .push(PoolEntry { handle, idle_frames: 0 });
        }
    }

    pub fn evict_stale(&mut self, buffers: &mut BufferStore, max_idle_frames: u32) {
        for handle in self.collect_stale(max_idle_frames) {
            let _ = buffers.destroy(handle);
        }
    }

    pub(crate) fn collect_stale(&mut self, max_idle_frames: u32) -> Vec<GpuBufferId> {
        let mut evicted = Vec::new();
        for entries in self.available.values_mut() {
            let mut i = 0;
            while i < entries.len() {
                entries[i].idle_frames += 1;
                if entries[i].idle_frames > max_idle_frames {
                    evicted.push(entries.swap_remove(i).handle);
                } else {
                    i += 1;
                }
            }
        }
        self.available.retain(|_, entries| !entries.is_empty());
        evicted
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
#[path = "tests/buffer_pool/mod.rs"]
mod tests;
