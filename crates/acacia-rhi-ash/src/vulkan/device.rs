use std::{
    ffi::c_char,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use acacia_rhi::{table::Table, AdapterInfo, GraphicsFeatures, ObjectKind, RhiError, RhiResult};
use ash::vk;

use super::{
    adapter::project_adapter_info,
    barriers::BarrierStateStore,
    bindings::{NativeBindGroup, NativeBindGroupLayout},
    device_setup::{device_extensions, enabled_features, select_queue_family, EnabledFeatures},
    features::{dynamic_rendering_available, separate_depth_stencil_layouts_available},
    instance::{VulkanError, VulkanInstance},
    pipelines::{NativeComputePipeline, NativeRenderPipeline},
    queries::NativeQuerySet,
    resources::{NativeBuffer, NativeSampler, NativeTexture, NativeTextureView},
    shaders::{NativeShader, ShaderEnvironment},
    submission::SubmissionState,
    surface_types::{NativeSurface, SurfaceFrameTable},
};

pub(crate) struct VulkanDevice {
    api_gate: Mutex<()>,
    pub(super) submissions: Mutex<SubmissionState>,
    pub(super) barrier_state: BarrierStateStore,
    pub(super) render_pipelines: Mutex<Table<Arc<NativeRenderPipeline>>>,
    pub(super) compute_pipelines: Mutex<Table<Arc<NativeComputePipeline>>>,
    pub(super) bind_groups: Mutex<Table<Arc<NativeBindGroup>>>,
    pub(super) shaders: Mutex<Table<NativeShader>>,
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
    adapter: AdapterInfo,
    enabled_features: GraphicsFeatures,
    pub(super) shader_environment: ShaderEnvironment,
    // This field is last, and every native child also retains it. The logical
    // device therefore cannot be destroyed before any child or allocation.
    pub(super) owner: Arc<DeviceOwner>,
}

pub(super) struct DeviceOwner {
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    api_version: u32,
    memory_properties: vk::PhysicalDeviceMemoryProperties,
    physical_limits: vk::PhysicalDeviceLimits,
    max_memory_allocation_count: u32,
    live_memory_allocations: AtomicU32,
    max_sampler_allocation_count: u32,
    live_sampler_allocations: AtomicU32,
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
        // SAFETY: both queries use a physical device advertised by the retained instance and
        // return fixed-size values with no borrowed Vulkan storage.
        let physical_features =
            unsafe { instance.raw().get_physical_device_features(physical_device) };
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

        let queue_priorities = [1.0_f32];
        let queue_create_info = vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&queue_priorities);
        let queue_create_infos = [queue_create_info];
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
        let extension_names = device_extensions(
            selected_features,
            api_version,
            &extension_properties,
            instance.surface_extension_enabled(),
        );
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

        // SAFETY: physical_device belongs to the retained instance; every
        // referenced array and feature-chain node outlives this synchronous
        // call, and no custom allocator is retained.
        let device = unsafe {
            instance
                .raw()
                .create_device(physical_device, &create_info, None)
        }
        .map_err(|error| VulkanError::from_vk("failed to create a Vulkan device", error))?;
        // SAFETY: queue index zero was requested from this family during device creation, and the
        // returned queue remains owned by the logical device.
        let queue = unsafe { device.get_device_queue(queue_family_index, 0) };
        let dynamic_rendering = extension_names
            .contains(&ash::khr::dynamic_rendering::NAME)
            .then(|| ash::khr::dynamic_rendering::Device::new(instance.raw(), &device));
        let draw_indirect_count = extension_names
            .contains(&ash::khr::draw_indirect_count::NAME)
            .then(|| ash::khr::draw_indirect_count::Device::new(instance.raw(), &device));

        let owner = Arc::new(DeviceOwner {
            device,
            physical_device,
            api_version,
            memory_properties,
            physical_limits: properties.limits,
            max_memory_allocation_count: properties.limits.max_memory_allocation_count,
            live_memory_allocations: AtomicU32::new(0),
            max_sampler_allocation_count: properties.limits.max_sampler_allocation_count,
            live_sampler_allocations: AtomicU32::new(0),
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
            adapter: project_adapter_info(adapter, selected_features),
            enabled_features: selected_features,
            shader_environment,
            owner,
        })
    }

    pub(crate) fn adapter(&self) -> &AdapterInfo {
        &self.adapter
    }

    pub(super) fn enabled_features(&self) -> GraphicsFeatures {
        self.enabled_features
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

    pub(super) fn independent_blend(&self) -> bool {
        self.independent_blend
    }

    pub(super) fn depth_bias_clamp(&self) -> bool {
        self.depth_bias_clamp
    }

    pub(super) fn reserve_memory_allocation(&self) -> RhiResult<()> {
        if !try_reserve_memory_allocation(
            &self.live_memory_allocations,
            self.max_memory_allocation_count,
        ) {
            return Err(RhiError::ResourceExhausted {
                reason: format!(
                    "Vulkan maxMemoryAllocationCount {} is exhausted",
                    self.max_memory_allocation_count
                ),
            });
        }
        Ok(())
    }

    pub(super) fn release_memory_allocation(&self) {
        let released = try_release_memory_allocation(&self.live_memory_allocations);
        debug_assert!(released, "Vulkan memory allocation counter underflow");
    }

    pub(super) fn free_memory(&self, memory: vk::DeviceMemory) {
        // SAFETY: callers transfer only live VkDeviceMemory allocated by this owner and release
        // each allocation exactly once.
        unsafe { self.device.free_memory(memory, None) };
        self.release_memory_allocation();
    }

    pub(super) fn sampler_anisotropy(&self) -> bool {
        self.sampler_anisotropy
    }

    pub(super) fn reserve_sampler(&self) -> RhiResult<()> {
        if !try_reserve_memory_allocation(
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
        let released = try_release_memory_allocation(&self.live_sampler_allocations);
        debug_assert!(released, "Vulkan sampler allocation counter underflow");
    }

    pub(super) fn max_sampler_anisotropy(&self) -> f32 {
        self.max_sampler_anisotropy
    }
}

fn try_reserve_memory_allocation(live: &AtomicU32, maximum: u32) -> bool {
    live.fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        (current < maximum).then_some(current + 1)
    })
    .is_ok()
}

fn try_release_memory_allocation(live: &AtomicU32) -> bool {
    live.fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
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
        debug_assert_eq!(self.live_memory_allocations.load(Ordering::Acquire), 0);
        debug_assert_eq!(self.live_sampler_allocations.load(Ordering::Acquire), 0);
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
mod tests {
    use std::sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    };

    use acacia_rhi::{BackendId, GraphicsFeatures, RhiDevice};

    use super::{
        try_release_memory_allocation, try_reserve_memory_allocation, VulkanDevice, VulkanInstance,
    };

    #[test]
    fn device_wrapper_is_send_and_sync() {
        fn assert_send_and_sync<T: Send + Sync>() {}

        assert_send_and_sync::<VulkanDevice>();
    }

    #[test]
    fn memory_allocation_reservations_stop_at_the_native_limit() {
        let live = AtomicU32::new(0);

        assert!(try_reserve_memory_allocation(&live, 2));
        assert!(try_reserve_memory_allocation(&live, 2));
        assert!(!try_reserve_memory_allocation(&live, 2));
        assert_eq!(live.load(Ordering::Acquire), 2);
        assert!(try_release_memory_allocation(&live));
        assert!(try_reserve_memory_allocation(&live, 2));
        assert!(try_release_memory_allocation(&live));
        assert!(try_release_memory_allocation(&live));
        assert!(!try_release_memory_allocation(&live));
    }

    // The default suite runs on machines where a Vulkan loader or physical device is absent.
    #[test]
    #[ignore]
    fn live_device_creation_uses_advertised_adapter() {
        let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
        let Some((physical_device, adapter)) = instance
            .advertised_adapter(0)
            .expect("the Vulkan adapter query succeeds")
        else {
            return;
        };
        let device = VulkanDevice::new(
            Arc::clone(&instance),
            physical_device,
            adapter,
            GraphicsFeatures::empty(),
        )
        .expect("the Vulkan logical device is created");

        assert_eq!(RhiDevice::adapter_info(&device).backend, BackendId::VULKAN);
    }
}
