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

struct PoolEntry {
    handle: GpuBufferId,
    idle_frames: u32,
}

pub struct BufferPool {
    available: HashMap<PoolKey, Vec<PoolEntry>>,
    in_use: HashMap<GpuBufferId, PoolKey>,
}

impl Resource for BufferPool {}

impl BufferPool {
    pub fn new() -> Self {
        Self {
            available: HashMap::new(),
            in_use: HashMap::new(),
        }
    }

    pub fn acquire(&mut self, buffers: &mut BufferStore, gpu: &GpuDevice, desc: &BufferDescriptor) -> GpuBufferId {
        let key = PoolKey {
            size: desc.size,
            usage: desc.usage,
            memory: desc.memory,
        };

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
#[path = "tests/buffer_pool/mod.rs"]
mod tests;
