use std::sync::{Arc, Mutex};

use acacia_rhi::{
    Extent3d, MemoryIntent, OrderedSubmission, RhiError, RhiResult, SubmissionId,
    SurfaceCapabilities, SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceFrameInfo,
    SurfaceHandle, SurfaceIssue, TextureDescriptor, TextureDimension, TextureHandle,
};
use ash::vk;

use super::{
    device::{VulkanDevice, lock},
    error::{resource_error, surface_error},
    resources::NativeTexture,
    surface_config::{SurfaceDetails, configuration_plan, validate_configuration},
    surface_mappings::{acquired_image, translate_capabilities},
    surface_types::{
        ConfiguredSurface, FrameSubmissionState, FrameSynchronization, NativeSurface,
        NativeSurfaceFrame, SurfaceFrameSynchronization,
    },
};

impl VulkanDevice {
    pub(super) fn create_surface_impl(
        &self,
        descriptor: SurfaceDescriptor,
    ) -> RhiResult<SurfaceHandle> {
        self.ensure_surface_support()?;
        let platform = self
            .owner
            .instance()
            .create_platform_surface(descriptor.target)?;
        let native = NativeSurface {
            value: platform.value,
            label: descriptor.label,
            _target: platform.target,
            configuration: None,
            owner: Arc::clone(&self.owner),
        };
        let loader = self.surface_loader();
        // SAFETY: the physical device and queue family belong to this instance, and native owns a
        // live surface created from the same instance.
        let supported = unsafe {
            loader.get_physical_device_surface_support(
                self.owner.physical_device(),
                self.owner.queue_family_index(),
                native.value,
            )
        }
        .map_err(|error| {
            surface_error("failed to query Vulkan queue presentation support", error)
        })?;
        if !supported {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "the selected Vulkan queue family cannot present to this target".into(),
            });
        }
        Ok(lock(&self.surfaces).insert(native))
    }

    pub(super) fn surface_capabilities_impl(
        &self,
        handle: SurfaceHandle,
    ) -> RhiResult<SurfaceCapabilities> {
        self.ensure_surface_support()?;
        let value = lock(&self.surfaces).get(handle)?.value;
        let details = self.surface_details(value)?;
        Ok(translate_capabilities(
            details.capabilities,
            &details.formats,
            &details.present_modes,
        ))
    }

    pub(super) fn configure_surface_impl(
        &self,
        handle: SurfaceHandle,
        configuration: &SurfaceConfiguration,
    ) -> RhiResult<()> {
        self.ensure_surface_support()?;
        validate_configuration(configuration)?;
        if self.surface_frames.any_for_surface(handle) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: "cannot reconfigure a surface with an acquired frame".into(),
            });
        }
        let (value, old_swapchain, label) = {
            let surfaces = lock(&self.surfaces);
            let surface = surfaces.get(handle)?;
            (
                surface.value,
                surface
                    .configuration
                    .as_ref()
                    .map_or(vk::SwapchainKHR::null(), |configured| configured.value),
                surface.label.clone(),
            )
        };
        let details = self.surface_details(value)?;
        if old_swapchain != vk::SwapchainKHR::null() {
            self.wait_for_surface_cleanup()?;
        }
        let configured = self.create_configured_surface(
            value,
            old_swapchain,
            label.as_deref(),
            configuration,
            &details,
        )?;
        let old = {
            let mut surfaces = lock(&self.surfaces);
            surfaces.get_mut(handle)?.configuration.replace(configured)
        };
        if let Some(old) = old {
            self.retire_surface_images(&old.image_handles)?;
            drop(old);
        }
        Ok(())
    }

    pub(super) fn acquire_surface_frame_impl(
        &self,
        handle: SurfaceHandle,
    ) -> RhiResult<SurfaceFrame> {
        self.ensure_surface_support()?;
        if self.surface_frames.any_for_surface(handle) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "the surface already has an acquired frame".into(),
            });
        }
        let (swapchain, synchronization) = {
            let mut surfaces = lock(&self.surfaces);
            let surface = surfaces.get_mut(handle)?;
            let configured =
                surface
                    .configuration
                    .as_mut()
                    .ok_or_else(|| RhiError::InvalidDescriptor {
                        object: "surface",
                        reason: "surface must be configured before frame acquisition".into(),
                    })?;
            if configured.needs_reconfigure {
                return Err(RhiError::Surface(SurfaceIssue::Outdated));
            }
            let index = configured.next_synchronization;
            configured.next_synchronization = (index + 1) % configured.synchronizations.len();
            (configured.value, configured.synchronizations[index])
        };
        // Finishing the previous frame waits for its latest submission, so this slot's
        // acquire semaphore has already been consumed before it is reused.
        let loader = self.swapchain_loader();
        // SAFETY: the swapchain and semaphore are live and owned by this device, timeout is
        // infinite, and Vulkan writes only the acquired image index.
        let (image_index, suboptimal) = acquired_image(unsafe {
            loader.acquire_next_image(
                swapchain,
                u64::MAX,
                synchronization.image_available,
                vk::Fence::null(),
            )
        })?;
        let (texture, extent, format, required_final_layout, rendering_finished) = {
            let surfaces = lock(&self.surfaces);
            let configured =
                surfaces.get(handle)?.configuration.as_ref().expect(
                    "the serialized API gate prevents configuration removal during acquire",
                );
            let image = usize::try_from(image_index).map_err(|_| RhiError::Backend {
                backend: acacia_rhi::BackendId::VULKAN,
                code: "SURFACE_IMAGE_INDEX_OVERFLOW".into(),
                message: "Vulkan returned a surface image index that does not fit usize".into(),
            })?;
            let texture =
                *configured
                    .image_handles
                    .get(image)
                    .ok_or_else(|| RhiError::Backend {
                        backend: acacia_rhi::BackendId::VULKAN,
                        code: "SURFACE_IMAGE_INDEX_INVALID".into(),
                        message: "Vulkan returned an image outside the configured swapchain".into(),
                    })?;
            let textures = lock(&self.textures);
            let required = textures
                .get(texture)?
                .required_final_layout
                .expect("configured swapchain images track their presentation layout");
            (
                texture,
                configured.extent,
                configured.format,
                required,
                configured.synchronizations[image].rendering_finished,
            )
        };
        let frame_sync = SurfaceFrameSynchronization {
            image_available: synchronization.image_available,
            // Presentation waits are not covered by the rendering submission fence. Tie this
            // semaphore to the acquired image, whose reacquisition guarantees its prior wait
            // has completed before the semaphore is signaled again.
            rendering_finished,
            texture,
            required_final_layout,
        };
        let token = self.surface_frames.insert(NativeSurfaceFrame {
            surface: handle,
            texture,
            image_index,
            swapchain,
            synchronization: frame_sync,
            submission: FrameSubmissionState::Acquired,
        });
        let texture_value = lock(&self.textures).get_cloned(texture)?;
        *lock(&texture_value.surface_frame) = Some(token);

        Ok(SurfaceFrame {
            surface: handle,
            token,
            texture,
            info: SurfaceFrameInfo {
                width: extent.width,
                height: extent.height,
                format,
                suboptimal,
            },
        })
    }

    /// Presents or discards `frame` once its final submission has run. The wait holds no lock,
    /// so other threads keep using the device while the GPU finishes the frame. The frame stays
    /// acquired until it retires, which keeps its surface from being configured, acquired or
    /// destroyed meanwhile, and no submission can use it after its final one.
    pub(super) fn finish_surface_frame(&self, frame: SurfaceFrame, present: bool) -> RhiResult<()> {
        let finished = self.serialized(|| self.finalize_surface_frame_impl(&frame))?;
        self.wait_for_submission(finished)?;
        self.serialized(|| self.retire_surface_frame_impl(frame, present))
    }

    /// Checks `frame` and ends it with a final submission, returning that submission.
    fn finalize_surface_frame_impl(&self, frame: &SurfaceFrame) -> RhiResult<SubmissionId> {
        self.ensure_surface_support()?;
        let native = self.surface_frames.get(frame.token)?;
        if native.surface != frame.surface || native.texture != frame.texture {
            return Err(RhiError::InvalidDescriptor {
                object: "surface frame",
                reason: "surface, token, and texture do not identify the same frame".into(),
            });
        }
        {
            let surfaces = lock(&self.surfaces);
            let configured = surfaces
                .get(frame.surface)?
                .configuration
                .as_ref()
                .ok_or(RhiError::Surface(SurfaceIssue::Outdated))?;
            if configured.value != native.swapchain {
                return Err(RhiError::Surface(SurfaceIssue::Outdated));
            }
        }
        let texture = lock(&self.textures).get_cloned(frame.texture)?;
        if *lock(&texture.surface_frame) != Some(frame.token) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface frame",
                reason: "transient texture ownership is inconsistent".into(),
            });
        }
        // A caller may present or discard without scheduling a final rendering submission.
        // Finalize through the same queue path to consume acquisition, transition the image,
        // and signal presentation even when the frame contains no commands.
        if !matches!(native.submission, FrameSubmissionState::Ready(_)) {
            self.submit_impl(
                OrderedSubmission {
                    label: None,
                    packets: Vec::new(),
                },
                &[frame.token],
            )?;
        }
        Ok(self
            .surface_frames
            .get(frame.token)?
            .submission
            .last_submission()
            .expect("a finalized frame has a submitted completion fence"))
    }

    /// Retires `frame`, whose final submission has run, and presents it or leaves its surface to
    /// be configured again.
    fn retire_surface_frame_impl(&self, frame: SurfaceFrame, present: bool) -> RhiResult<()> {
        let native = self.surface_frames.remove(frame.token)?;
        let texture = lock(&self.textures).get_cloned(frame.texture)?;
        let retired_views =
            lock(&self.texture_views).remove_where(|view| view.texture == frame.texture);
        drop(retired_views);
        drop(lock(&self.textures).remove(frame.texture)?);
        self.barrier_state.remove_texture(frame.texture);
        *lock(&texture.surface_frame) = None;
        let replacement = lock(&self.textures).insert(texture);
        {
            let mut surfaces = lock(&self.surfaces);
            let configured = surfaces
                .get_mut(frame.surface)?
                .configuration
                .as_mut()
                .ok_or(RhiError::Surface(SurfaceIssue::Outdated))?;
            let image = usize::try_from(native.image_index)
                .expect("an acquired swapchain image index already fit usize");
            *configured
                .image_handles
                .get_mut(image)
                .expect("the acquired image remains part of the serialized swapchain") =
                replacement;
            if !present {
                // Core Vulkan cannot return an acquired image without presenting it. Retiring the
                // token is safe, but the swapchain must be recreated before another acquisition.
                configured.needs_reconfigure = true;
            }
        }
        if !present {
            return Ok(());
        }

        let wait_semaphores = [native.synchronization.rendering_finished];
        let swapchains = [native.swapchain];
        let image_indices = [native.image_index];
        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait_semaphores)
            .swapchains(&swapchains)
            .image_indices(&image_indices);
        let loader = self.swapchain_loader();
        // SAFETY: the queue, swapchain, image index, and semaphore all belong to this device. The
        // submission path is responsible for signaling the waited semaphore before presentation.
        match unsafe { loader.queue_present(self.owner.queue(), &present_info) } {
            Ok(_suboptimal) => Ok(()),
            Err(error) => {
                if error == vk::Result::ERROR_OUT_OF_DATE_KHR {
                    if let Ok(surface) = lock(&self.surfaces).get_mut(frame.surface) {
                        if let Some(configured) = surface.configuration.as_mut() {
                            configured.needs_reconfigure = true;
                        }
                    }
                }
                Err(surface_error(
                    "failed to present a Vulkan surface frame",
                    error,
                ))
            }
        }
    }

    pub(super) fn destroy_surface_impl(&self, handle: SurfaceHandle) -> RhiResult<()> {
        self.ensure_surface_support()?;
        if self.surface_frames.any_for_surface(handle) {
            return Err(RhiError::InvalidDescriptor {
                object: "surface",
                reason: "cannot destroy a surface with an acquired frame".into(),
            });
        }
        let image_handles = lock(&self.surfaces)
            .get(handle)?
            .configuration
            .as_ref()
            .map(|configured| configured.image_handles.clone())
            .unwrap_or_default();
        self.wait_for_surface_cleanup()?;
        self.retire_surface_images(&image_handles)?;
        drop(lock(&self.surfaces).remove(handle)?);
        Ok(())
    }

    fn create_configured_surface(
        &self,
        surface: vk::SurfaceKHR,
        old_swapchain: vk::SwapchainKHR,
        label: Option<&str>,
        configuration: &SurfaceConfiguration,
        details: &SurfaceDetails,
    ) -> RhiResult<ConfiguredSurface> {
        let plan = configuration_plan(
            configuration,
            details,
            self.owner.swapchain_mutable_format_enabled(),
        )?;
        let mut format_list =
            vk::ImageFormatListCreateInfo::default().view_formats(&plan.view_formats);
        let mut create_info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(plan.image_count)
            .image_format(plan.surface_format.format)
            .image_color_space(plan.surface_format.color_space)
            .image_extent(plan.extent)
            .image_array_layers(1)
            .image_usage(plan.usage)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(details.capabilities.current_transform)
            .composite_alpha(plan.alpha_mode)
            .present_mode(plan.present_mode)
            .clipped(true)
            .old_swapchain(old_swapchain);
        if plan.mutable_format {
            create_info = create_info
                .flags(vk::SwapchainCreateFlagsKHR::MUTABLE_FORMAT)
                .push_next(&mut format_list);
        }
        let loader = self.swapchain_loader();
        // SAFETY: all selected values were queried from this surface, the old swapchain remains
        // live for the call, and all create-info references outlive this synchronous invocation.
        let value = unsafe { loader.create_swapchain(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan swapchain", error))?;
        // SAFETY: value is a live swapchain created by this device and ash owns returned storage.
        let images = match unsafe { loader.get_swapchain_images(value) } {
            Ok(images) => images,
            Err(error) => {
                // SAFETY: value was created above and no child objects have been created for it.
                unsafe { loader.destroy_swapchain(value, None) };
                return Err(resource_error(
                    "failed to enumerate Vulkan swapchain images",
                    error,
                ));
            }
        };
        if images.is_empty() {
            // SAFETY: value is newly created and no operation or child object refers to it.
            unsafe { loader.destroy_swapchain(value, None) };
            return Err(RhiError::Backend {
                backend: acacia_rhi::BackendId::VULKAN,
                code: "EMPTY_SWAPCHAIN".into(),
                message: "Vulkan returned a swapchain with no images".into(),
            });
        }
        let synchronizations = match self.create_frame_synchronizations(images.len()) {
            Ok(synchronizations) => synchronizations,
            Err(error) => {
                // SAFETY: no operation references the newly created swapchain.
                unsafe { loader.destroy_swapchain(value, None) };
                return Err(error);
            }
        };
        let descriptor = Arc::new(TextureDescriptor {
            label: Some(label.map_or_else(
                || "Vulkan surface frame".into(),
                |label| format!("{label} surface frame"),
            )),
            size: Extent3d {
                width: plan.extent.width,
                height: plan.extent.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: configuration.format,
            usage: configuration.usage,
            memory: MemoryIntent::GpuOnly,
            view_formats: configuration.view_formats.clone(),
        });
        let image_handles = images
            .into_iter()
            .map(|image| {
                lock(&self.textures).insert(Arc::new(NativeTexture {
                    value: image,
                    allocation: None,
                    format: plan.surface_format.format,
                    descriptor: Arc::clone(&descriptor),
                    surface_frame: Mutex::new(None),
                    required_final_layout: Some(vk::ImageLayout::PRESENT_SRC_KHR),
                    destroy_image: false,
                    shared: None,
                    owner: Arc::clone(&self.owner),
                }))
            })
            .collect();

        Ok(ConfiguredSurface {
            value,
            extent: plan.extent,
            format: configuration.format,
            image_handles,
            synchronizations,
            next_synchronization: 0,
            needs_reconfigure: false,
            owner: Arc::clone(&self.owner),
        })
    }

    fn create_frame_synchronizations(&self, count: usize) -> RhiResult<Vec<FrameSynchronization>> {
        let mut synchronizations = Vec::with_capacity(count);
        for _ in 0..count {
            match self.create_frame_synchronization() {
                Ok(synchronization) => synchronizations.push(synchronization),
                Err(error) => {
                    self.destroy_frame_synchronizations(&synchronizations);
                    return Err(error);
                }
            }
        }
        Ok(synchronizations)
    }

    fn create_frame_synchronization(&self) -> RhiResult<FrameSynchronization> {
        let semaphore_info = vk::SemaphoreCreateInfo::default();
        // SAFETY: the create info is fully initialized and no custom allocator is retained.
        let image_available =
            unsafe { self.owner.raw().create_semaphore(&semaphore_info, None) }
                .map_err(|error| resource_error("failed to create a surface semaphore", error))?;
        // SAFETY: the create info is fully initialized and no custom allocator is retained.
        let rendering_finished =
            match unsafe { self.owner.raw().create_semaphore(&semaphore_info, None) } {
                Ok(semaphore) => semaphore,
                Err(error) => {
                    // SAFETY: image_available was created above and is not referenced by any work.
                    unsafe { self.owner.raw().destroy_semaphore(image_available, None) };
                    return Err(resource_error(
                        "failed to create a surface semaphore",
                        error,
                    ));
                }
            };
        Ok(FrameSynchronization {
            image_available,
            rendering_finished,
        })
    }

    fn destroy_frame_synchronizations(&self, synchronizations: &[FrameSynchronization]) {
        for synchronization in synchronizations {
            // SAFETY: these handles were created by this device and creation rollback occurs
            // before any of them can be referenced by an acquire or submission.
            unsafe {
                self.owner
                    .raw()
                    .destroy_semaphore(synchronization.image_available, None);
                self.owner
                    .raw()
                    .destroy_semaphore(synchronization.rendering_finished, None);
            }
        }
    }

    fn retire_surface_images(&self, handles: &[TextureHandle]) -> RhiResult<()> {
        let retired_views =
            lock(&self.texture_views).remove_where(|view| handles.contains(&view.texture));
        drop(retired_views);
        let mut textures = lock(&self.textures);
        for handle in handles {
            drop(textures.remove(*handle)?);
            self.barrier_state.remove_texture(*handle);
        }
        Ok(())
    }

    fn surface_details(&self, surface: vk::SurfaceKHR) -> RhiResult<SurfaceDetails> {
        let loader = self.surface_loader();
        let physical_device = self.owner.physical_device();
        // SAFETY: physical_device and surface belong to the same retained live instance.
        let capabilities =
            unsafe { loader.get_physical_device_surface_capabilities(physical_device, surface) }
                .map_err(|error| {
                    surface_error("failed to query Vulkan surface capabilities", error)
                })?;
        // SAFETY: physical_device and surface belong to the same retained live instance, and ash
        // owns the storage returned by the enumeration.
        let formats =
            unsafe { loader.get_physical_device_surface_formats(physical_device, surface) }
                .map_err(|error| surface_error("failed to query Vulkan surface formats", error))?;
        // SAFETY: physical_device and surface belong to the same retained live instance, and ash
        // owns the storage returned by the enumeration.
        let present_modes =
            unsafe { loader.get_physical_device_surface_present_modes(physical_device, surface) }
                .map_err(|error| {
                surface_error("failed to query Vulkan surface present modes", error)
            })?;
        Ok(SurfaceDetails {
            capabilities,
            formats,
            present_modes,
        })
    }

    fn ensure_surface_support(&self) -> RhiResult<()> {
        if !self.owner.instance().surface_extension_enabled()
            || !self.owner.swapchain_extension_enabled()
        {
            return Err(RhiError::Unsupported {
                operation: "Vulkan surface presentation",
            });
        }
        Ok(())
    }

    fn wait_for_surface_cleanup(&self) -> RhiResult<()> {
        // SAFETY: the logical device is live and the serialized API gate prevents another backend
        // operation from being introduced while this wait establishes the destruction boundary.
        unsafe { self.owner.raw().device_wait_idle() }
            .map_err(|error| surface_error("failed to idle Vulkan surface work", error))
    }

    fn surface_loader(&self) -> ash::khr::surface::Instance {
        ash::khr::surface::Instance::new(self.owner.instance().entry(), self.owner.instance().raw())
    }

    fn swapchain_loader(&self) -> ash::khr::swapchain::Device {
        ash::khr::swapchain::Device::new(self.owner.instance().raw(), self.owner.raw())
    }
}
