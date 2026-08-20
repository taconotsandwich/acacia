use std::collections::HashMap;

use acacia_ecs::Resource;

use crate::device::GpuDevice;
use crate::handle::TextureHandle;
use crate::texture_store::{TextureDescriptor, TextureStore};
use crate::{MemoryIntent, TextureDimension, TextureFormat};

#[derive(Hash, Eq, PartialEq, Clone)]
struct PoolKey {
    format: TextureFormat,
    width: u32,
    height: u32,
    depth_or_array_layers: u32,
    mip_level_count: u32,
    sample_count: u32,
    dimension: TextureDimension,
    usage_bits: u32,
    memory: MemoryIntent,
}

struct PoolEntry {
    handle: TextureHandle,
    idle_frames: u32,
}

pub struct TexturePool {
    available: HashMap<PoolKey, Vec<PoolEntry>>,
    in_use: HashMap<TextureHandle, PoolKey>,
}

impl Resource for TexturePool {}

impl TexturePool {
    pub fn new() -> Self {
        Self {
            available: HashMap::new(),
            in_use: HashMap::new(),
        }
    }

    pub fn acquire(
        &mut self,
        textures: &mut TextureStore,
        gpu: &GpuDevice,
        desc: &TextureDescriptor,
    ) -> TextureHandle {
        self.acquire_with_memory(textures, gpu, desc, MemoryIntent::GpuOnly)
    }

    pub fn acquire_with_memory(
        &mut self,
        textures: &mut TextureStore,
        gpu: &GpuDevice,
        desc: &TextureDescriptor,
        memory: MemoryIntent,
    ) -> TextureHandle {
        let key = PoolKey {
            format: desc.format,
            width: desc.size.width,
            height: desc.size.height,
            depth_or_array_layers: desc.size.depth_or_array_layers,
            mip_level_count: desc.mip_level_count,
            sample_count: desc.sample_count,
            dimension: desc.dimension,
            usage_bits: desc.usage.bits(),
            memory,
        };

        if let Some(entries) = self.available.get_mut(&key) {
            if let Some(entry) = entries.pop() {
                self.in_use.insert(entry.handle, key);
                return entry.handle;
            }
        }

        let handle = textures.create_with_memory(gpu, desc, memory);
        self.in_use.insert(handle, key);
        handle
    }

    pub fn release(&mut self, handle: TextureHandle) {
        if let Some(key) = self.in_use.remove(&handle) {
            self.available.entry(key).or_default().push(PoolEntry {
                handle,
                idle_frames: 0,
            });
        }
    }

    pub fn evict_stale(&mut self, textures: &mut TextureStore, max_idle_frames: u32) {
        for entries in self.available.values_mut() {
            let mut i = 0;
            while i < entries.len() {
                entries[i].idle_frames += 1;
                if entries[i].idle_frames > max_idle_frames {
                    let entry = entries.swap_remove(i);
                    let _ = textures.destroy(entry.handle);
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

impl Default for TexturePool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/texture_pool/mod.rs"]
mod tests;
