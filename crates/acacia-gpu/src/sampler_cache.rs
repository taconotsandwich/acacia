use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;
use acacia_rhi::SamplerDescriptor;

use crate::api::Sampler;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::GpuSamplerId;
use crate::slot_map::SlotMap;

pub struct SamplerCache {
    slots: SlotMap<Sampler>,
    cache: HashMap<u64, GpuSamplerId>,
}

impl Resource for SamplerCache {}

impl SamplerCache {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("sampler"),
            cache: HashMap::new(),
        }
    }

    pub fn get_or_create(&mut self, gpu: &GpuDevice, desc: &SamplerDescriptor) -> GpuSamplerId {
        let hash = hash_sampler_desc(desc);
        if let Some(&handle) = self.cache.get(&hash)
            && self.slots.get(handle).is_ok()
        {
            return handle;
        }
        let sampler = gpu.create_sampler(desc).expect("validated Acacia sampler descriptor");
        let handle = self.slots.insert(sampler);
        self.cache.insert(hash, handle);
        handle
    }

    pub fn get(&self, handle: GpuSamplerId) -> Result<&Sampler, GpuError> {
        self.slots.get(handle)
    }
}

impl Default for SamplerCache {
    fn default() -> Self {
        Self::new()
    }
}

fn hash_sampler_desc(desc: &SamplerDescriptor) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    desc.address_mode_u.hash(&mut hasher);
    desc.address_mode_v.hash(&mut hasher);
    desc.address_mode_w.hash(&mut hasher);
    desc.mag_filter.hash(&mut hasher);
    desc.min_filter.hash(&mut hasher);
    desc.mipmap_filter.hash(&mut hasher);
    desc.lod_min_clamp.to_bits().hash(&mut hasher);
    desc.lod_max_clamp.to_bits().hash(&mut hasher);
    desc.compare.hash(&mut hasher);
    desc.max_anisotropy.hash(&mut hasher);
    desc.border_color.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "tests/sampler_cache/mod.rs"]
mod tests;
