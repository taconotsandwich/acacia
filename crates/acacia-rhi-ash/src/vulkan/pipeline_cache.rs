use super::instance::VulkanError;
use acacia_paths::pipeline_cache::{DiskPipelineCache, MAX_PIPELINE_CACHE_BYTES};
use ash::vk;
use std::time::{Duration, Instant};

pub(super) struct PipelineCache {
    pub handle: vk::PipelineCache,
    disk: Option<DiskPipelineCache>,
    dirty: u32,
    last_save: Instant,
}

pub(super) fn header(properties: &vk::PhysicalDeviceProperties) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(32);
    for word in [32, 1, properties.vendor_id, properties.device_id] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&properties.pipeline_cache_uuid);
    bytes
}

impl PipelineCache {
    pub fn new(
        device: &ash::Device,
        properties: &vk::PhysicalDeviceProperties,
    ) -> Result<Self, VulkanError> {
        let mut identity = header(properties);
        identity.extend_from_slice(&properties.driver_version.to_le_bytes());
        identity.extend_from_slice(&properties.api_version.to_le_bytes());
        identity.extend_from_slice(std::env::consts::OS.as_bytes());
        identity.extend_from_slice(std::env::consts::ARCH.as_bytes());
        let disk = DiskPipelineCache::for_device("ash-vulkan", &identity);
        let initial = disk
            .as_ref()
            .and_then(|disk| disk.load().ok().flatten())
            .filter(|data| data.starts_with(&header(properties)));
        let info = vk::PipelineCacheCreateInfo::default()
            .initial_data(initial.as_deref().unwrap_or_default());
        // SAFETY: bytes were checksum-checked and match this app, driver, device,
        // and Vulkan header. They remain live for the synchronous call.
        let created = unsafe { device.create_pipeline_cache(&info, None) };
        let handle = match created {
            Ok(cache) => cache,
            Err(_) if initial.is_some() => {
                // SAFETY: an empty cache has no initial data or retained pointers.
                unsafe {
                    device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
                }
                .map_err(|error| VulkanError::from_vk("create pipeline cache", error))?
            }
            Err(error) => return Err(VulkanError::from_vk("create pipeline cache", error)),
        };
        if std::env::var_os("ACACIA_PIPELINE_PROFILE").is_some() {
            eprintln!(
                "pipeline_disk_cache loaded_bytes={}",
                initial.as_ref().map_or(0, Vec::len)
            );
        }
        Ok(Self {
            handle,
            disk,
            dirty: 0,
            last_save: Instant::now(),
        })
    }

    pub fn checkpoint(&mut self, device: &ash::Device) {
        self.dirty += 1;
        if self.dirty >= 16 || self.last_save.elapsed() >= Duration::from_secs(2) {
            self.save(device);
        }
    }

    pub fn save(&mut self, device: &ash::Device) {
        if self.dirty == 0 {
            return;
        }
        self.last_save = Instant::now();
        let Some(disk) = &self.disk else {
            return;
        };
        let mut size = 0;
        // SAFETY: caller holds the device's cache mutex, excluding every create,
        // query and destruction using this handle. Null data queries the size.
        let result = unsafe {
            (device.fp_v1_0().get_pipeline_cache_data)(
                device.handle(),
                self.handle,
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if result != vk::Result::SUCCESS || size > MAX_PIPELINE_CACHE_BYTES {
            return;
        }
        let mut bytes = vec![0u8; size];
        // SAFETY: the same mutex remains held, and bytes has the queried capacity.
        let result = unsafe {
            (device.fp_v1_0().get_pipeline_cache_data)(
                device.handle(),
                self.handle,
                &mut size,
                bytes.as_mut_ptr().cast(),
            )
        };
        if result == vk::Result::SUCCESS && size <= bytes.len() {
            bytes.truncate(size);
            if disk.save(&bytes).is_ok() {
                self.dirty = 0;
            }
        }
    }

    pub fn destroy(&mut self, device: &ash::Device) {
        self.save(device);
        // SAFETY: the owner drops only after all children, with exclusive cache
        // access and before the logical device is destroyed.
        unsafe { device.destroy_pipeline_cache(self.handle, None) };
    }
}
