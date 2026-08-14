use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use acacia_ecs::Resource;

use crate::api::{Sampler, SamplerDescriptor};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::SamplerHandle;
use crate::slot_map::SlotMap;

pub struct SamplerCache {
    slots: SlotMap<Sampler>,
    cache: HashMap<u64, SamplerHandle>,
}

impl Resource for SamplerCache {}

impl SamplerCache {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("sampler"),
            cache: HashMap::new(),
        }
    }

    pub fn get_or_create(
        &mut self,
        gpu: &GpuDevice,
        desc: &SamplerDescriptor<'_>,
    ) -> SamplerHandle {
        let hash = hash_sampler_desc(desc);
        if let Some(&handle) = self.cache.get(&hash) {
            if self.slots.get(handle).is_ok() {
                return handle;
            }
        }
        let sampler = gpu
            .create_sampler(desc)
            .expect("validated Acacia sampler descriptor");
        let handle = self.slots.insert(sampler);
        self.cache.insert(hash, handle);
        handle
    }

    pub fn get(&self, handle: SamplerHandle) -> Result<&Sampler, GpuError> {
        self.slots.get(handle)
    }
}

impl Default for SamplerCache {
    fn default() -> Self {
        Self::new()
    }
}

fn hash_sampler_desc(desc: &SamplerDescriptor<'_>) -> u64 {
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
    desc.anisotropy_clamp.hash(&mut hasher);
    desc.border_color.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::FilterMode;
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn sampler_dedup() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut cache = SamplerCache::new();
        let desc = SamplerDescriptor {
            label: Some("linear"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        };
        let h1 = cache.get_or_create(&gpu, &desc);
        let h2 = cache.get_or_create(&gpu, &desc);
        assert_eq!(h1, h2);
    }

    #[test]
    fn different_desc_different_handle() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut cache = SamplerCache::new();
        let linear = SamplerDescriptor {
            label: Some("linear"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        };
        let nearest = SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            ..Default::default()
        };
        let h1 = cache.get_or_create(&gpu, &linear);
        let h2 = cache.get_or_create(&gpu, &nearest);
        assert_ne!(h1, h2);
    }
}
