use acacia_paths::pipeline_cache::DiskPipelineCache;
use std::time::{Duration, Instant};

pub(crate) struct Persistence {
    disk: DiskPipelineCache,
    dirty: u32,
    last_save: Instant,
}

pub(crate) fn create(
    device: &wgpu::Device,
    adapter: &wgpu::Adapter,
) -> (Option<wgpu::PipelineCache>, Option<Persistence>) {
    let info = adapter.get_info();
    if info.backend != wgpu::Backend::Vulkan || !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return (None, None);
    }
    let identity = format!("{info:?};{};{}", std::env::consts::OS, std::env::consts::ARCH);
    let disk = DiskPipelineCache::for_device("wgpu-vulkan", identity.as_bytes());
    let data = disk.as_ref().and_then(|disk| disk.load().ok().flatten());
    // SAFETY: only get_data output is written by this store. Its checksum and
    // exact app/device/driver key were validated; wgpu also validates its header.
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("Acacia disk pipeline cache"),
            data: data.as_deref(),
            fallback: true,
        })
    };
    let persistence = disk.map(|disk| Persistence {
        disk,
        dirty: 0,
        last_save: Instant::now(),
    });
    (Some(cache), persistence)
}

impl Persistence {
    pub fn checkpoint(&mut self, cache: &wgpu::PipelineCache, force: bool) {
        self.dirty += u32::from(!force);
        if self.dirty != 0 && (force || self.dirty >= 16 || self.last_save.elapsed() >= Duration::from_secs(2)) {
            self.last_save = Instant::now();
            if let Some(data) = cache.get_data()
                && self.disk.save(&data).is_ok()
            {
                self.dirty = 0;
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/pipeline_cache/mod.rs"]
mod tests;
