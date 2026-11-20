use std::{
    ffi::{CStr, c_char},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
};

use acacia_rhi::{
    AdapterInfo, GraphicsFeatures, ObjectKind, RhiError, RhiResult, TransferCounters, table::Table,
};
use ash::vk;

use super::{
    adapter::project_adapter_info,
    barriers::BarrierStateStore,
    bindings::{NativeBindGroup, NativeBindGroupLayout},
    device_setup::{EnabledFeatures, device_extensions, enabled_features, select_queue_family},
    features::{dynamic_rendering_available, separate_depth_stencil_layouts_available},
    instance::{VulkanError, VulkanInstance},
    pipelines::{NativeComputePipeline, NativeRenderPipeline},
    queries::NativeQuerySet,
    resources::{NativeBuffer, NativeSampler, NativeTexture, NativeTextureView},
    shaders::{NativeShader, ShaderEnvironment},
    staging::StagingPool,
    submission::SubmissionState,
    surface_types::{NativeSurface, SurfaceFrameTable},
    video_decode_queue::{VideoDecodeQueue, video_decode_setup},
};

pub(crate) struct VulkanDevice {
    api_gate: Mutex<()>,
    pub(super) submissions: Mutex<SubmissionState>,
    pub(super) barrier_state: BarrierStateStore,
    pub(super) render_pipelines: Mutex<Table<Arc<NativeRenderPipeline>>>,
    pub(super) compute_pipelines: Mutex<Table<Arc<NativeComputePipeline>>>,
    pub(super) bind_groups: Mutex<Table<Arc<NativeBindGroup>>>,
    pub(super) shaders: Mutex<Table<Arc<NativeShader>>>,
    pub(super) bind_group_layouts: Mutex<Table<NativeBindGroupLayout>>,
    // Views precede textures so ordinary field destruction preserves Vulkan's
    // parent-child order even when the caller drops the whole device at once.
    pub(super) texture_views: Mutex<Table<Arc<NativeTextureView>>>,
    pub(super) textures: Mutex<Table<Arc<NativeTexture>>>,
    pub(super) surface_frames: SurfaceFrameTable,
    pub(super) surfaces: Mutex<Table<NativeSurface>>,
    pub(super) buffers: Mutex<Table<Arc<NativeBuffer>>>,
    pub(super) samplers: Mutex<Table<Arc<NativeSampler>>>,
    pub(super) query_sets: Mutex<Table<Arc<NativeQuerySet>>>,
    pub(super) staging: StagingPool,
    adapter: AdapterInfo,
    enabled_features: GraphicsFeatures,
    timestamp_valid_bits: u32,
    pub(super) shader_environment: ShaderEnvironment,
    /// Fence waits begun, so a test can tell when a thread has blocked on the GPU.
    #[cfg(test)]
    pub(super) fence_waits: std::sync::atomic::AtomicUsize,
    // This field is last, and every native child also retains it. The logical
    // device therefore cannot be destroyed before any child or allocation.
    pub(super) owner: Arc<DeviceOwner>,
}

pub(super) struct DeviceOwner {
    device: ash::Device,
    allocator: Option<vk_mem::Allocator>,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    pub(super) pipeline_feedback: bool,
    pub(super) pipeline_cache: Mutex<super::pipeline_cache::PipelineCache>,
    memory_properties: vk::PhysicalDeviceMemoryProperties,
    physical_limits: vk::PhysicalDeviceLimits,
    max_sampler_allocation_count: u32,
    live_sampler_allocations: AtomicU32,
    pub(super) transfers: TransferCounters,
    independent_blend: bool,
    depth_bias_clamp: bool,
    sampler_anisotropy: bool,
    max_sampler_anisotropy: f32,
    queue: vk::Queue,
    queue_family_index: u32,
    swapchain_extension_enabled: bool,
    swapchain_mutable_format_enabled: bool,
    // Present only below the core version that promoted the entry points, so recording picks the
    // loader without paying a proc-address lookup per command.
    dynamic_rendering: Option<ash::khr::dynamic_rendering::Device>,
    draw_indirect_count: Option<ash::khr::draw_indirect_count::Device>,
    #[cfg(unix)]
    external_memory_fd: Option<ash::khr::external_memory_fd::Device>,
    video_decode: Option<(VideoDecodeQueue, vk::Queue)>,
    enabled_extensions: Arc<[&'static CStr]>,
    instance: Arc<VulkanInstance>,
}

impl VulkanDevice {
    pub(crate) fn new(
        instance: Arc<VulkanInstance>,
        physical_device: vk::PhysicalDevice,
        adapter: AdapterInfo,
        selected_features: GraphicsFeatures,
    ) -> Result<Self, VulkanError> {
        // SAFETY: physical_device was advertised by this live instance and the
        // returned properties contain no borrowed Vulkan-owned storage.
        let properties = unsafe {
            instance
                .raw()
                .get_physical_device_properties(physical_device)
        };
        let api_version = instance.effective_api_version(properties.api_version);
        // SAFETY: the features query uses a physical device advertised by the retained instance
        // and returns a fixed-size value with no borrowed Vulkan storage.
        let physical_features =
            unsafe { instance.raw().get_physical_device_features(physical_device) };
        // SAFETY: `physical_device` is the same device the retained `instance` advertised and
        // queried above, and the call returns an owned, fixed-size `PhysicalDeviceMemoryProperties`
        // that borrows no Vulkan storage.
        let memory_properties = unsafe {
            instance
                .raw()
                .get_physical_device_memory_properties(physical_device)
        };
        let sampler_anisotropy = physical_features.sampler_anisotropy != vk::FALSE;
        // SAFETY: physical_device belongs to this instance and ash owns the
        // temporary output allocation used by the enumeration call.
        let extension_properties = unsafe {
            instance
                .raw()
                .enumerate_device_extension_properties(physical_device)
        }
        .map_err(|error| {
            VulkanError::from_vk("failed to enumerate Vulkan device extensions", error)
        })?;
        if !dynamic_rendering_available(api_version, &extension_properties) {
            return Err(VulkanError::new(
                "DYNAMIC_RENDERING_UNAVAILABLE",
                "Vulkan dynamic rendering is unavailable on this device",
            ));
        }
        if !separate_depth_stencil_layouts_available(api_version, &extension_properties) {
            return Err(VulkanError::new(
                "SEPARATE_DEPTH_STENCIL_LAYOUTS_UNAVAILABLE",
                "Vulkan separate depth/stencil layouts are unavailable on this device",
            ));
        }
        let mut supported_dynamic_rendering = vk::PhysicalDeviceDynamicRenderingFeatures::default();
        let mut supported_separate_depth_stencil_layouts =
            vk::PhysicalDeviceSeparateDepthStencilLayoutsFeatures::default();
        let mut feature_query = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut supported_dynamic_rendering)
            .push_next(&mut supported_separate_depth_stencil_layouts);
        // SAFETY: both promoted feature structures are available through their effective core
        // versions or checked extensions and remain borrowed for this synchronous query.
        unsafe {
            instance
                .raw()
                .get_physical_device_features2(physical_device, &mut feature_query)
        };
        if supported_dynamic_rendering.dynamic_rendering == vk::FALSE {
            return Err(VulkanError::new(
                "DYNAMIC_RENDERING_UNSUPPORTED",
                "Vulkan device does not support the dynamicRendering feature",
            ));
        }
        if supported_separate_depth_stencil_layouts.separate_depth_stencil_layouts == vk::FALSE {
            return Err(VulkanError::new(
                "SEPARATE_DEPTH_STENCIL_LAYOUTS_UNSUPPORTED",
                "Vulkan device does not support the separateDepthStencilLayouts feature",
            ));
        }
        // SAFETY: physical_device belongs to this live instance and ash copies
        // the queue-family properties into owned Rust storage.
        let queue_properties = unsafe {
            instance
                .raw()
                .get_physical_device_queue_family_properties(physical_device)
        };
        let queue_family_index = select_queue_family(&queue_properties)?;
        let video_decode = video_decode_setup(
            instance.raw(),
            physical_device,
            api_version,
            &extension_properties,
        );

        let queue_priorities = [1.0_f32];
        let mut queue_create_infos = vec![
            vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family_index)
                .queue_priorities(&queue_priorities),
        ];
        // Queue create infos must name distinct families; a decode family shared with
        // rendering reuses the rendering queue under the same submission gate.
        if let Some(setup) = video_decode
            .as_ref()
            .filter(|setup| setup.queue.family_index != queue_family_index)
        {
            queue_create_infos.push(
                vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(setup.queue.family_index)
                    .queue_priorities(&queue_priorities),
            );
        }
        let EnabledFeatures {
            core,
            mut dynamic_rendering,
            mut separate_depth_stencil_layouts,
            mut storage16,
            mut multiview,
            mut vulkan12,
        } = enabled_features(selected_features, api_version, physical_features);
        let shader_environment = ShaderEnvironment::new(
            selected_features,
            &core,
            &storage16,
            &multiview,
            vulkan12.as_ref(),
        );
        let mut extension_names = device_extensions(
            selected_features,
            api_version,
            &extension_properties,
            instance.surface_extension_enabled(),
        );
        if let Some(setup) = &video_decode {
            extension_names.extend(setup.extensions.iter().copied());
        }
        let extension_name_ptrs: Vec<*const c_char> =
            extension_names.iter().map(|name| name.as_ptr()).collect();
        let swapchain_extension_enabled = extension_names.contains(&ash::khr::swapchain::NAME);
        let swapchain_mutable_format_enabled =
            extension_names.contains(&ash::khr::swapchain_mutable_format::NAME);

        let mut create_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&extension_name_ptrs)
            .enabled_features(&core)
            .push_next(&mut dynamic_rendering)
            .push_next(&mut storage16)
            .push_next(&mut multiview);
        if let Some(features) = separate_depth_stencil_layouts.as_mut() {
            create_info = create_info.push_next(features);
        }
        if let Some(features) = vulkan12.as_mut() {
            create_info = create_info.push_next(features);
        }
        let mut synchronization2 =
            vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true);
        if video_decode.is_some() {
            create_info = create_info.push_next(&mut synchronization2);
        }

        // SAFETY: physical_device belongs to the retained instance; every
        // referenced array and feature-chain node outlives this synchronous
        // call, and no custom allocator is retained.
        let device = unsafe {
            instance
                .raw()
                .create_device(physical_device, &create_info, None)
        }
        .map_err(|error| VulkanError::from_vk("failed to create a Vulkan device", error))?;
        let mut allocator_info =
            vk_mem::AllocatorCreateInfo::new(instance.raw(), &device, physical_device);
        allocator_info.vulkan_api_version = api_version;
        // No optional VMA extension flags: the logical device enables neither memory budget,
        // memory priority, device-coherent memory, nor buffer device addresses. Core allocation
        // entry points are selected from the same effective API version as device creation.
        // SAFETY: owner retains the instance/device until after allocator destruction.
        let allocator = match unsafe { vk_mem::Allocator::new(allocator_info) } {
            Ok(allocator) => allocator,
            Err(error) => {
                // SAFETY: no children were created and VMA cleaned up its failed initialization.
                unsafe { device.destroy_device(None) };
                return Err(VulkanError::from_vk(
                    "failed to create Vulkan allocator",
                    error,
                ));
            }
        };
        // SAFETY: queue index zero was requested from this family during device creation, and the
        // returned queue remains owned by the logical device.
        let queue = unsafe { device.get_device_queue(queue_family_index, 0) };
        let dynamic_rendering = extension_names
            .contains(&ash::khr::dynamic_rendering::NAME)
            .then(|| ash::khr::dynamic_rendering::Device::new(instance.raw(), &device));
        let draw_indirect_count = extension_names
            .contains(&ash::khr::draw_indirect_count::NAME)
            .then(|| ash::khr::draw_indirect_count::Device::new(instance.raw(), &device));
        #[cfg(unix)]
        let external_memory_fd = extension_names
            .contains(&ash::khr::external_memory_fd::NAME)
            .then(|| ash::khr::external_memory_fd::Device::new(instance.raw(), &device));
        let video_decode = video_decode.map(|setup| {
            // SAFETY: this family and index were requested during device creation, and the
            // returned queue remains owned by the logical device.
            let queue = unsafe {
                device.get_device_queue(setup.queue.family_index, setup.queue.queue_index)
            };
            (setup.queue, queue)
        });

        let pipeline_cache = match super::pipeline_cache::PipelineCache::new(&device, &properties) {
            Ok(cache) => cache,
            Err(error) => {
                drop(allocator);
                // SAFETY: no live children remain after allocator destruction.
                unsafe { device.destroy_device(None) };
                return Err(error);
            }
        };
        let owner = Arc::new(DeviceOwner {
            device,
            pipeline_cache: Mutex::new(pipeline_cache),
            allocator: Some(allocator),
            physical_device,
            api_version,
            pipeline_feedback: api_version >= vk::API_VERSION_1_3
                || extension_names.contains(&ash::ext::pipeline_creation_feedback::NAME),
            memory_properties,
            physical_limits: properties.limits,
            max_sampler_allocation_count: properties.limits.max_sampler_allocation_count,
            live_sampler_allocations: AtomicU32::new(0),
            transfers: TransferCounters::default(),
            independent_blend: physical_features.independent_blend != vk::FALSE,
            depth_bias_clamp: physical_features.depth_bias_clamp != vk::FALSE,
            sampler_anisotropy,
            max_sampler_anisotropy: properties.limits.max_sampler_anisotropy,
            queue,
            queue_family_index,
            swapchain_extension_enabled,
            swapchain_mutable_format_enabled,
            dynamic_rendering,
            draw_indirect_count,
            #[cfg(unix)]
            external_memory_fd,
            video_decode,
            enabled_extensions: Arc::from(extension_names),
            instance,
        });

        Ok(Self {
            api_gate: Mutex::new(()),
            submissions: Mutex::new(SubmissionState::default()),
            barrier_state: BarrierStateStore::default(),
            render_pipelines: Mutex::new(Table::new(ObjectKind::RenderPipeline, 6)),
            compute_pipelines: Mutex::new(Table::new(ObjectKind::ComputePipeline, 7)),
            bind_groups: Mutex::new(Table::new(ObjectKind::BindGroup, 8)),
            shaders: Mutex::new(Table::new(ObjectKind::Shader, 5)),
            bind_group_layouts: Mutex::new(Table::new(ObjectKind::BindGroupLayout, 9)),
            texture_views: Mutex::new(Table::new(ObjectKind::TextureView, 3)),
            textures: Mutex::new(Table::new(ObjectKind::Texture, 2)),
            surface_frames: SurfaceFrameTable::new(),
            surfaces: Mutex::new(Table::new(ObjectKind::Surface, 11)),
            buffers: Mutex::new(Table::new(ObjectKind::Buffer, 1)),
            samplers: Mutex::new(Table::new(ObjectKind::Sampler, 4)),
            query_sets: Mutex::new(Table::new(ObjectKind::QuerySet, 10)),
            staging: StagingPool::default(),
            adapter: project_adapter_info(adapter, selected_features),
            enabled_features: selected_features,
            timestamp_valid_bits: queue_properties[queue_family_index as usize]
                .timestamp_valid_bits,
            shader_environment,
            #[cfg(test)]
            fence_waits: Default::default(),
            owner,
        })
    }

    pub(crate) fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    pub(super) fn enabled_features(&self) -> GraphicsFeatures {
        self.enabled_features
    }

    pub(super) fn timestamp_valid_bits(&self) -> u32 {
        self.timestamp_valid_bits
    }

    pub(super) fn serialized<T>(&self, operation: impl FnOnce() -> T) -> T {
        let _guard = lock(&self.api_gate);
        operation()
    }
}

impl DeviceOwner {
    pub(super) fn raw(&self) -> &ash::Device {
        &self.device
    }

    pub(super) fn allocator(&self) -> &vk_mem::Allocator {
        self.allocator
            .as_ref()
            .expect("allocator outlives every child")
    }

    pub(super) fn memory_statistics(&self) -> Result<MemoryStatistics, vk::Result> {
        let statistics = self.allocator().calculate_statistics()?.total.statistics;
        Ok(MemoryStatistics {
            blocks: statistics.blockCount,
            allocations: statistics.allocationCount,
            block_bytes: statistics.blockBytes,
            allocation_bytes: statistics.allocationBytes,
        })
    }

    pub(super) fn memory_properties(&self) -> &vk::PhysicalDeviceMemoryProperties {
        &self.memory_properties
    }

    pub(super) fn api_version(&self) -> u32 {
        self.api_version
    }

    pub(super) fn format_properties(&self, format: vk::Format) -> vk::FormatProperties {
        // SAFETY: the physical device belongs to the retained live instance and the result is
        // returned by value.
        unsafe {
            self.instance
                .raw()
                .get_physical_device_format_properties(self.physical_device, format)
        }
    }

    pub(super) fn image_format_properties(
        &self,
        format: vk::Format,
        image_type: vk::ImageType,
        tiling: vk::ImageTiling,
        usage: vk::ImageUsageFlags,
        flags: vk::ImageCreateFlags,
    ) -> Result<vk::ImageFormatProperties, vk::Result> {
        // SAFETY: the exact image tuple is queried against the physical device retained by this
        // owner, and Vulkan writes the returned properties by value.
        unsafe {
            self.instance
                .raw()
                .get_physical_device_image_format_properties(
                    self.physical_device,
                    format,
                    image_type,
                    tiling,
                    usage,
                    flags,
                )
        }
    }

    pub(super) fn physical_limits(&self) -> &vk::PhysicalDeviceLimits {
        &self.physical_limits
    }

    pub(super) fn physical_device(&self) -> vk::PhysicalDevice {
        self.physical_device
    }

    pub(super) fn instance(&self) -> &VulkanInstance {
        &self.instance
    }

    pub(super) fn queue(&self) -> vk::Queue {
        self.queue
    }

    pub(super) fn queue_family_index(&self) -> u32 {
        self.queue_family_index
    }

    pub(super) fn swapchain_extension_enabled(&self) -> bool {
        self.swapchain_extension_enabled
    }

    pub(super) fn swapchain_mutable_format_enabled(&self) -> bool {
        self.swapchain_mutable_format_enabled
    }

    pub(super) fn dynamic_rendering(&self) -> Option<&ash::khr::dynamic_rendering::Device> {
        self.dynamic_rendering.as_ref()
    }

    pub(super) fn draw_indirect_count(&self) -> Option<&ash::khr::draw_indirect_count::Device> {
        self.draw_indirect_count.as_ref()
    }

    #[cfg(unix)]
    pub(super) fn external_memory_fd(&self) -> Option<&ash::khr::external_memory_fd::Device> {
        self.external_memory_fd.as_ref()
    }

    pub(super) fn video_decode_queue(&self) -> Option<(VideoDecodeQueue, vk::Queue)> {
        self.video_decode
    }

    pub(super) fn enabled_extensions(&self) -> &Arc<[&'static CStr]> {
        &self.enabled_extensions
    }

    pub(super) fn independent_blend(&self) -> bool {
        self.independent_blend
    }

    pub(super) fn depth_bias_clamp(&self) -> bool {
        self.depth_bias_clamp
    }

    pub(super) fn sampler_anisotropy(&self) -> bool {
        self.sampler_anisotropy
    }

    pub(super) fn reserve_sampler(&self) -> RhiResult<()> {
        if !try_reserve_sampler(
            &self.live_sampler_allocations,
            self.max_sampler_allocation_count,
        ) {
            return Err(RhiError::ResourceExhausted {
                reason: format!(
                    "Vulkan maxSamplerAllocationCount {} is exhausted",
                    self.max_sampler_allocation_count
                ),
            });
        }
        Ok(())
    }

    pub(super) fn release_sampler(&self) {
        let released = try_release_sampler(&self.live_sampler_allocations);
        debug_assert!(released, "Vulkan sampler allocation counter underflow");
    }

    pub(super) fn max_sampler_anisotropy(&self) -> f32 {
        self.max_sampler_anisotropy
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct MemoryStatistics {
    pub blocks: u32,
    pub allocations: u32,
    pub block_bytes: u64,
    pub allocation_bytes: u64,
}

fn try_reserve_sampler(live: &AtomicU32, maximum: u32) -> bool {
    live.try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        (current < maximum).then_some(current + 1)
    })
    .is_ok()
}

fn try_release_sampler(live: &AtomicU32) -> bool {
    live.try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        current.checked_sub(1)
    })
    .is_ok()
}

impl Drop for VulkanDevice {
    fn drop(&mut self) {
        // Waiting precedes retirement of every fence, command pool, command buffer, staging
        // allocation, and retained resource. Table fields are dropped only after this body.
        // SAFETY: owner retains the live logical device and no other thread can use &self while
        // VulkanDevice is being dropped.
        unsafe {
            let _ = self.owner.raw().device_wait_idle();
        }
        self.retire_all_submissions();
    }
}

impl Drop for DeviceOwner {
    fn drop(&mut self) {
        debug_assert_eq!(
            self.memory_statistics().map(|stats| stats.allocations),
            Ok(0)
        );
        debug_assert_eq!(self.live_sampler_allocations.load(Ordering::Acquire), 0);
        // VMA owns cached VkDeviceMemory blocks even after its last allocation was freed.
        // Rust drops fields after this body, so explicitly drop VMA before vkDestroyDevice.
        lock(&self.pipeline_cache).destroy(&self.device);
        drop(self.allocator.take());
        // SAFETY: the VulkanDevice waited idle before its table fields dropped, and every child
        // retains this owner, so the final Arc is released only after all children are destroyed.
        unsafe { self.device.destroy_device(None) };
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "../tests/vulkan/device/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/vulkan/device/allocation.rs"]
mod allocation_tests;
