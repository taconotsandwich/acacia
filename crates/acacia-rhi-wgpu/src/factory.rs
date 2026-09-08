use std::sync::Arc;

use acacia_rhi::{
    AdapterInfo, AdapterRequest, BackendId, OpenedDevice, RhiBackendFactory, RhiError, RhiFuture,
    RhiResult, SharedSurfaceTarget,
};
use parking_lot::Mutex;

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
use ash::{khr, vk};

use crate::{
    capabilities::{adapter_info, requested_limits, required_format_features, wgpu_features},
    device::{VideoQueueSelection, WgpuDevice},
    surface::OwnedSurface,
};

pub struct WgpuBackendFactory {
    #[cfg(target_arch = "wasm32")]
    data: send_wrapper::SendWrapper<FactoryData>,
    #[cfg(not(target_arch = "wasm32"))]
    data: FactoryData,
}

struct FactoryData {
    instance: wgpu::Instance,
    last_enumeration: Mutex<Option<CachedAdapters>>,
}

struct CachedAdapters {
    surface_key: Option<usize>,
    adapters: Vec<(wgpu::Adapter, bool)>,
}

impl WgpuBackendFactory {
    #[must_use]
    pub fn new() -> Self {
        #[cfg(target_os = "android")]
        let flags = wgpu::InstanceFlags::empty();
        #[cfg(not(target_os = "android"))]
        let flags = wgpu::InstanceFlags::default();
        let data = FactoryData {
            instance: wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::PRIMARY,
                flags,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            }),
            last_enumeration: Mutex::new(None),
        };
        #[cfg(target_arch = "wasm32")]
        let data = send_wrapper::SendWrapper::new(data);
        Self { data }
    }

    async fn matching_adapters(
        &self,
        target: Option<SharedSurfaceTarget>,
    ) -> RhiResult<Vec<(wgpu::Adapter, bool)>> {
        let surface = target
            .map(|target| OwnedSurface::new(&self.data.instance, target))
            .transpose()?;
        let mut matching = Vec::new();
        for adapter in self
            .data
            .instance
            .enumerate_adapters(wgpu::Backends::PRIMARY)
            .await
        {
            let can_present = surface
                .as_ref()
                .is_some_and(|surface| adapter.is_surface_supported(&surface.surface));
            if surface.is_none() || can_present {
                matching.push((adapter, can_present));
            }
        }
        Ok(matching)
    }
}

impl Default for WgpuBackendFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl RhiBackendFactory for WgpuBackendFactory {
    fn backend_id(&self) -> BackendId {
        BackendId::WGPU
    }

    fn enumerate_adapters(
        &self,
        compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async move {
            let surface_key = compatible_surface.as_ref().map(surface_key);
            let adapters = self.matching_adapters(compatible_surface).await?;
            let result = adapters
                .iter()
                .enumerate()
                .map(|(index, (adapter, can_present))| {
                    Ok(adapter_info(
                        adapter,
                        u32::try_from(index).map_err(|_| RhiError::ResourceExhausted {
                            reason: "wgpu exposed more than u32::MAX adapters".into(),
                        })?,
                        *can_present,
                        None,
                    ))
                })
                .collect();
            *self.data.last_enumeration.lock() = Some(CachedAdapters {
                surface_key,
                adapters,
            });
            result
        })
    }

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async move {
            let surface_key = request.compatible_surface.as_ref().map(surface_key);
            let cached = self
                .data
                .last_enumeration
                .lock()
                .as_ref()
                .filter(|cached| cached.surface_key == surface_key)
                .map(|cached| cached.adapters.clone());
            let adapters = match cached {
                Some(adapters) => adapters,
                None => self.matching_adapters(request.compatible_surface).await?,
            };
            let index = request.adapter_index as usize;
            let (adapter, can_present) =
                adapters
                    .into_iter()
                    .nth(index)
                    .ok_or(RhiError::AdapterNotFound {
                        backend: BackendId::WGPU,
                        adapter_index: request.adapter_index,
                    })?;
            let supported_info = adapter_info(&adapter, request.adapter_index, can_present, None);
            let requirements = request.device.requirements.normalized_for_device_request(
                request.device.optional_features,
                &supported_info.capabilities,
            );
            requirements.validate_against(&supported_info.capabilities)?;
            let features = wgpu_features(requirements.features);
            let features = required_format_features(&requirements.formats, &adapter, features)?;
            let limits = requested_limits(&requirements.limits, &adapter.limits(), features);
            let descriptor = wgpu::DeviceDescriptor {
                label: request.device.label.as_deref(),
                required_features: features,
                required_limits: limits,
                ..Default::default()
            };
            let opened = request_device(&adapter, &descriptor)
                .await
                .map_err(|error| RhiError::DeviceRequestRejected {
                    backend: BackendId::WGPU,
                    reason: error.to_string(),
                })?;
            let (device, queue) = (opened.device, opened.queue);
            let enabled = (device.features(), device.limits());
            let mut info =
                adapter_info(&adapter, request.adapter_index, can_present, Some(enabled));
            info.capabilities.timestamp_period_picoseconds = acacia_rhi::Fact::estimated(
                (f64::from(queue.get_timestamp_period()) * 1_000.0).round() as u64,
            );
            let device = Arc::new(WgpuDevice::new(
                self.data.instance.clone(),
                adapter,
                device,
                queue,
                opened.video_queue,
                info.clone(),
            ));
            Ok(OpenedDevice {
                adapter: info,
                device,
            })
        })
    }
}

struct OpenedWgpuDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    video_queue: Option<VideoQueueSelection>,
}

async fn request_device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
) -> Result<OpenedWgpuDevice, wgpu::RequestDeviceError> {
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
    if let Some(opened) = request_vulkan_video_device(adapter, descriptor) {
        return Ok(opened);
    }

    let (device, queue) = adapter.request_device(descriptor).await?;
    Ok(OpenedWgpuDevice {
        device,
        queue,
        video_queue: None,
    })
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
fn request_vulkan_video_device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
) -> Option<OpenedWgpuDevice> {
    // SAFETY: the HAL adapter is inspected and used only while its guard is
    // alive. The raw device created by `open_with_callback` is immediately
    // returned to wgpu, which assumes ownership through create_device_from_hal.
    let hal_adapter = unsafe { adapter.as_hal::<wgpu::hal::vulkan::Api>()? };
    let shared_instance = hal_adapter.shared_instance();
    let raw_instance = shared_instance.raw_instance();
    let physical_device = hal_adapter.raw_physical_device();
    // SAFETY: the physical-device handle belongs to this live instance.
    let physical_properties =
        unsafe { raw_instance.get_physical_device_properties(physical_device) };
    if shared_instance.instance_api_version() < vk::API_VERSION_1_3
        || physical_properties.api_version < vk::API_VERSION_1_3
    {
        return None;
    }
    // SAFETY: the physical device belongs to `raw_instance` and both remain
    // alive under the HAL adapter guard.
    let extensions = unsafe {
        raw_instance
            .enumerate_device_extension_properties(physical_device)
            .ok()?
    };
    let required_extensions = [
        khr::video_queue::NAME,
        khr::video_decode_queue::NAME,
        khr::video_decode_av1::NAME,
    ];
    if required_extensions.iter().any(|required| {
        !extensions.iter().any(|available| {
            available
                .extension_name_as_c_str()
                .is_ok_and(|name| name == *required)
        })
    }) {
        return None;
    }

    // SAFETY: this only queries a procedure address on the live instance held
    // by the HAL adapter; the static C string is NUL terminated.
    let has_required_instance_queries = unsafe {
        let entry = shared_instance.entry();
        let handle = raw_instance.handle();
        entry
            .get_instance_proc_addr(
                handle,
                c"vkGetPhysicalDeviceQueueFamilyProperties2".as_ptr(),
            )
            .is_some()
            && entry
                .get_instance_proc_addr(handle, c"vkGetPhysicalDeviceFeatures2".as_ptr())
                .is_some()
    };
    if !has_required_instance_queries
        || !physical_device_supports_synchronization2(raw_instance, physical_device)
    {
        return None;
    }
    let families = video_queue_families(raw_instance, physical_device);
    let (family_index, _) = families
        .iter()
        .enumerate()
        .filter(|(_, family)| family.supports_av1_decode())
        .min_by_key(|(_, family)| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))?;
    let family_index = u32::try_from(family_index).ok()?;
    let selection = VideoQueueSelection {
        family_index,
        queue_index: 0,
    };

    let mut synchronization2 =
        Box::new(vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true));
    let synchronization2_ptr = std::ptr::from_mut(synchronization2.as_mut());
    let callback = Box::new(
        move |arguments: wgpu::hal::vulkan::CreateDeviceCallbackArgs<'_, '_, '_>| {
            for extension in required_extensions {
                if !arguments.extensions.contains(&extension) {
                    arguments.extensions.push(extension);
                }
            }
            let family_is_already_requested = arguments
                .queue_create_infos
                .iter()
                .any(|info| info.queue_family_index == family_index);
            if !family_is_already_requested {
                arguments.queue_create_infos.push(
                    vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(family_index)
                        .queue_priorities(&VIDEO_QUEUE_PRIORITIES),
                );
            }
            // SAFETY: `synchronization2_ptr` points into the Box retained until
            // open_with_callback completes; linking it preserves any prior chain.
            unsafe {
                (*synchronization2_ptr).p_next = arguments.create_info.p_next.cast_mut();
            }
            arguments.create_info.p_next = synchronization2_ptr.cast();
        },
    );
    // SAFETY: the callback only adds extensions the physical device advertised
    // and a queue info for a family with a nonzero queue count. It never removes
    // a wgpu feature or queue. The priority array has static lifetime.
    let hal_device = unsafe {
        hal_adapter
            .open_with_callback(
                descriptor.required_features,
                &descriptor.required_limits,
                &descriptor.memory_hints,
                Some(callback),
            )
            .ok()?
    };
    drop(synchronization2);
    // SAFETY: the logical device was just created from `raw_instance` and
    // remains owned by `hal_device`; querying a static command name is read-only.
    let has_pipeline_barrier2 = unsafe {
        raw_instance
            .get_device_proc_addr(
                hal_device.device.raw_device().handle(),
                c"vkCmdPipelineBarrier2".as_ptr(),
            )
            .is_some()
    };
    if !has_pipeline_barrier2 {
        return None;
    }
    // SAFETY: `hal_device` was opened from this adapter guard with precisely
    // the features and limits in `descriptor`; ownership transfers to wgpu.
    let (device, queue) = unsafe {
        adapter
            .create_device_from_hal(hal_device, descriptor)
            .ok()?
    };
    Some(OpenedWgpuDevice {
        device,
        queue,
        video_queue: Some(selection),
    })
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
#[derive(Clone, Copy)]
struct VideoQueueFamily {
    queue_flags: vk::QueueFlags,
    queue_count: u32,
    codec_operations: vk::VideoCodecOperationFlagsKHR,
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
impl VideoQueueFamily {
    fn supports_av1_decode(self) -> bool {
        self.queue_count > 0
            && self
                .queue_flags
                .contains(vk::QueueFlags::VIDEO_DECODE_KHR | vk::QueueFlags::TRANSFER)
            && self
                .codec_operations
                .contains(vk::VideoCodecOperationFlagsKHR::DECODE_AV1)
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
fn video_queue_families(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> Vec<VideoQueueFamily> {
    let mut count = 0_u32;
    // SAFETY: the physical device belongs to this live instance; a null output
    // pointer requests only the stable queue-family count.
    unsafe {
        (instance
            .fp_v1_1()
            .get_physical_device_queue_family_properties2)(
            physical_device,
            &mut count,
            std::ptr::null_mut(),
        )
    };
    let mut video_properties = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count as usize];
    let mut properties = vec![vk::QueueFamilyProperties2::default(); count as usize];
    for (properties, video) in properties.iter_mut().zip(&mut video_properties) {
        properties.p_next = std::ptr::from_mut(video).cast();
    }
    let capacity = count;
    // SAFETY: every root and pNext output structure is initialized and remains
    // stable for the call; `capacity` matches both writable vector lengths.
    unsafe {
        (instance
            .fp_v1_1()
            .get_physical_device_queue_family_properties2)(
            physical_device,
            &mut count,
            properties.as_mut_ptr(),
        )
    };
    let written = usize::try_from(count.min(capacity)).unwrap_or(properties.len());
    properties
        .into_iter()
        .zip(video_properties)
        .take(written)
        .map(|(properties, video)| VideoQueueFamily {
            queue_flags: properties.queue_family_properties.queue_flags,
            queue_count: properties.queue_family_properties.queue_count,
            codec_operations: video.video_codec_operations,
        })
        .collect()
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
fn physical_device_supports_synchronization2(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
) -> bool {
    let mut synchronization2 = vk::PhysicalDeviceSynchronization2Features::default();
    let mut features = vk::PhysicalDeviceFeatures2 {
        p_next: std::ptr::from_mut(&mut synchronization2).cast(),
        ..Default::default()
    };
    // SAFETY: the physical device belongs to this instance and the initialized
    // feature pNext chain remains writable and stable for the query.
    unsafe { instance.get_physical_device_features2(physical_device, &mut features) };
    synchronization2.synchronization2 != 0
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "android"))]
static VIDEO_QUEUE_PRIORITIES: [f32; 1] = [1.0];

fn surface_key(target: &SharedSurfaceTarget) -> usize {
    target.get() as *const dyn acacia_rhi::WindowSurfaceTarget as *const () as usize
}
