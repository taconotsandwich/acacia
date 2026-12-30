use std::collections::HashMap;

use acacia_ecs::Resource;
use acacia_rhi::{MemoryIntent, TextureDescriptor, TextureDimension, TextureFormat};

use crate::device::GpuDevice;
use crate::handle::GpuTextureId;
use crate::texture_store::TextureStore;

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
    view_formats: Vec<TextureFormat>,
}

impl PoolKey {
    fn from_descriptor(desc: &TextureDescriptor) -> Self {
        Self {
            format: desc.format,
            width: desc.size.width,
            height: desc.size.height,
            depth_or_array_layers: desc.size.depth_or_array_layers,
            mip_level_count: desc.mip_level_count,
            sample_count: desc.sample_count,
            dimension: desc.dimension,
            usage_bits: desc.usage.bits(),
            memory: desc.memory,
            view_formats: desc.view_formats.clone(),
        }
    }
}

struct PoolEntry {
    handle: GpuTextureId,
    idle_frames: u32,
}

pub struct TexturePool {
    available: HashMap<PoolKey, Vec<PoolEntry>>,
    in_use: HashMap<GpuTextureId, PoolKey>,
}

/// Intra-frame alias scope that reuses retired handles with matching
/// descriptors while keeping every physical handle checked out of
/// [`TexturePool`] until the scope is released.
pub struct TextureAliasScope<'a> {
    pool: &'a mut TexturePool,
    reusable: HashMap<PoolKey, Vec<GpuTextureId>>,
    owned: Vec<GpuTextureId>,
}

impl<'a> TextureAliasScope<'a> {
    pub fn acquire(&mut self, textures: &mut TextureStore, gpu: &GpuDevice, desc: &TextureDescriptor) -> GpuTextureId {
        let key = PoolKey::from_descriptor(desc);
        if let Some(handles) = self.reusable.get_mut(&key)
            && let Some(handle) = handles.pop()
        {
            return handle;
        }
        let handle = self.pool.acquire_with_key(textures, gpu, desc, key);
        self.owned.push(handle);
        handle
    }

    pub fn retire(&mut self, handle: GpuTextureId) {
        if let Some(key) = self.pool.in_use.get(&handle).cloned() {
            let handles = self.reusable.entry(key).or_default();
            debug_assert!(
                !handles.contains(&handle),
                "texture handle {handle:?} retired twice in alias scope"
            );
            handles.push(handle);
        }
    }

    pub fn finish(self) -> Vec<GpuTextureId> {
        self.owned
    }
}

impl Resource for TexturePool {}

impl TexturePool {
    pub fn new() -> Self {
        Self {
            available: HashMap::new(),
            in_use: HashMap::new(),
        }
    }

    pub fn alias_scope(&mut self) -> TextureAliasScope<'_> {
        TextureAliasScope {
            pool: self,
            reusable: HashMap::new(),
            owned: Vec::new(),
        }
    }

    pub fn acquire(&mut self, textures: &mut TextureStore, gpu: &GpuDevice, desc: &TextureDescriptor) -> GpuTextureId {
        self.acquire_with_key(textures, gpu, desc, PoolKey::from_descriptor(desc))
    }

    fn acquire_with_key(
        &mut self,
        textures: &mut TextureStore,
        gpu: &GpuDevice,
        desc: &TextureDescriptor,
        key: PoolKey,
    ) -> GpuTextureId {
        if let Some(entries) = self.available.get_mut(&key)
            && let Some(entry) = entries.pop()
        {
            self.in_use.insert(entry.handle, key);
            return entry.handle;
        }

        let handle = textures.create(gpu, desc);
        self.in_use.insert(handle, key);
        handle
    }

    pub fn release(&mut self, handle: GpuTextureId) {
        if let Some(key) = self.in_use.remove(&handle) {
            self.available
                .entry(key)
                .or_default()
                .push(PoolEntry { handle, idle_frames: 0 });
        }
    }

    pub fn evict_stale(&mut self, textures: &mut TextureStore, max_idle_frames: u32) {
        for handle in self.collect_stale(max_idle_frames) {
            let _ = textures.destroy(handle);
        }
    }

    pub(crate) fn collect_stale(&mut self, max_idle_frames: u32) -> Vec<GpuTextureId> {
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

impl Default for TexturePool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/texture_pool/mod.rs"]
mod tests;
