use std::collections::HashMap;

use acacia_core::{CompareFunction, FilterMode};
use acacia_ecs::Resource;
use acacia_rhi::{AddressMode, SamplerBorderColor, SamplerDescriptor};

use crate::api::Sampler;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::GpuSamplerId;
use crate::slot_map::SlotMap;

pub struct SamplerCache {
    slots: SlotMap<Sampler>,
    cache: HashMap<SamplerKey, GpuSamplerId>,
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
        let key = SamplerKey::of(desc);
        if let Some(&handle) = self.cache.get(&key)
            && self.slots.get(handle).is_ok()
        {
            return handle;
        }
        let sampler = gpu.create_sampler(desc).expect("validated Acacia sampler descriptor");
        let handle = self.slots.insert(sampler);
        self.cache.insert(key, handle);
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

/// Every field of a [`SamplerDescriptor`] that changes the sampler it creates,
/// compared whole, so two descriptors share a sampler only when they would
/// create the same one. The label names a sampler without changing it, so it
/// is left out. Clamps compare by bit pattern, which gives `f32` an `Eq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SamplerKey {
    address_modes: [AddressMode; 3],
    mag_filter: FilterMode,
    min_filter: FilterMode,
    mipmap_filter: FilterMode,
    lod_clamp_bits: [u32; 2],
    compare: Option<CompareFunction>,
    border_color: Option<SamplerBorderColor>,
    max_anisotropy: u16,
}

impl SamplerKey {
    fn of(desc: &SamplerDescriptor) -> Self {
        Self {
            address_modes: [desc.address_mode_u, desc.address_mode_v, desc.address_mode_w],
            mag_filter: desc.mag_filter,
            min_filter: desc.min_filter,
            mipmap_filter: desc.mipmap_filter,
            lod_clamp_bits: [desc.lod_min_clamp.to_bits(), desc.lod_max_clamp.to_bits()],
            compare: desc.compare,
            border_color: desc.border_color,
            max_anisotropy: desc.max_anisotropy,
        }
    }
}

#[cfg(test)]
#[path = "tests/sampler_cache/mod.rs"]
mod tests;
