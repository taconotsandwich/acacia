//! Textures whose memory another process maps, exported and imported as opaque file descriptors.
//!
//! The creating device gives the image memory of its own, exports it, and leaves the image
//! resting in one layout, owned by the external queue family. The importing device binds the same
//! memory to an identical image. Every submission that uses a shared image acquires it at its
//! first use and releases it after its last command (see `barriers::sharing`), so each process
//! orders its use with its own fences alone.

use std::sync::Arc;

#[cfg(unix)]
use acacia_rhi::TextureUsages;
use ash::vk;

use super::device::DeviceOwner;

/// Memory bound to one shared image, freed once the image is destroyed.
pub(super) struct SharedImageMemory {
    pub memory: vk::DeviceMemory,
    pub resting: vk::ImageLayout,
    owner: Arc<DeviceOwner>,
}

impl Drop for SharedImageMemory {
    fn drop(&mut self) {
        // SAFETY: NativeTexture destroys its image in its Drop body, before this field drops, and
        // nothing else in this process binds the memory.
        unsafe { self.owner.raw().free_memory(self.memory, None) };
    }
}

/// The layout a shared image rests in between submissions: sampled when it can be, otherwise
/// general. Both processes derive it from the same usage.
#[cfg(unix)]
pub(super) fn resting_layout(usage: TextureUsages) -> vk::ImageLayout {
    if usage.contains(TextureUsages::TEXTURE_BINDING) {
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    } else {
        vk::ImageLayout::GENERAL
    }
}

#[cfg(unix)]
mod opaque_fd {
    use std::{
        os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
        sync::{Arc, Mutex},
    };

    use acacia_rhi::{
        RhiError, RhiResult, SharedMemoryHandle, SharedTextureMemory, TextureDescriptor,
        TextureHandle, validate_shared_texture_descriptor, validation::validate_texture_descriptor,
    };
    use ash::vk;
    use serde::{Deserialize, Serialize};

    use super::{SharedImageMemory, resting_layout};
    use crate::vulkan::{
        barriers::{SharedImage, initial_barrier, release_barrier},
        device::{DeviceOwner, VulkanDevice, lock},
        error::{backend_error, resource_error},
        image,
        resources::{NativeTexture, native_format},
        submission_lifetime::{OwnedCommandPool, OwnedFence},
    };

    pub(super) const LAYOUT_TAG: [u8; 4] = *b"AVK1";
    const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags =
        vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

    /// What the importing device checks before it maps exported memory.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub(in crate::vulkan) struct ExportedLayout {
        pub tag: [u8; 4],
        pub device_uuid: [u8; vk::UUID_SIZE],
        pub driver_uuid: [u8; vk::UUID_SIZE],
        pub allocation_size: u64,
        pub memory_type_index: u32,
        pub width: u32,
        pub height: u32,
        pub format: u16,
        pub usage: u32,
    }

    impl ExportedLayout {
        pub fn encode(&self) -> Vec<u8> {
            postcard::to_stdvec(self).expect("a fixed-size layout always encodes")
        }

        pub fn decode(bytes: &[u8]) -> RhiResult<Self> {
            match postcard::from_bytes::<Self>(bytes) {
                Ok(layout) if layout.tag == LAYOUT_TAG => Ok(layout),
                _ => Err(invalid(
                    "the shared memory layout was not exported by a Vulkan device",
                )),
            }
        }

        /// Checks that this device can map the memory into an image made from `descriptor`.
        pub fn check(
            &self,
            identity: &DeviceIdentity,
            descriptor: &TextureDescriptor,
        ) -> RhiResult<()> {
            if self.device_uuid != identity.device_uuid || self.driver_uuid != identity.driver_uuid
            {
                return Err(RhiError::Unsupported {
                    operation: "shared textures from another device or driver",
                });
            }
            if self.width != descriptor.size.width
                || self.height != descriptor.size.height
                || self.format != descriptor.format.stable_code()
                || self.usage != descriptor.usage.bits()
            {
                return Err(invalid(
                    "the descriptor differs from the one the memory was exported with",
                ));
            }
            Ok(())
        }
    }

    /// Which physical device and driver made a device's memory.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::vulkan) struct DeviceIdentity {
        pub device_uuid: [u8; vk::UUID_SIZE],
        pub driver_uuid: [u8; vk::UUID_SIZE],
    }

    impl DeviceIdentity {
        fn of(owner: &DeviceOwner) -> Self {
            let mut id = vk::PhysicalDeviceIDProperties::default();
            let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
            // SAFETY: Vulkan 1.1 is the minimum API version, the physical device belongs to the
            // retained instance, and the chained output structure outlives the call.
            unsafe {
                owner
                    .instance()
                    .raw()
                    .get_physical_device_properties2(owner.physical_device(), &mut properties)
            };
            Self {
                device_uuid: id.device_uuid,
                driver_uuid: id.driver_uuid,
            }
        }
    }

    fn invalid(reason: &str) -> RhiError {
        RhiError::InvalidDescriptor {
            object: "shared texture",
            reason: reason.to_string(),
        }
    }

    /// The first memory type in `bits`, preferring device-local memory.
    fn memory_type(properties: &vk::PhysicalDeviceMemoryProperties, bits: u32) -> Option<u32> {
        let types = &properties.memory_types[..properties.memory_type_count as usize];
        let allowed = |index: &usize| bits & (1 << index) != 0;
        let index = (0..types.len())
            .filter(allowed)
            .find(|&index| {
                types[index]
                    .property_flags
                    .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .or_else(|| (0..types.len()).find(allowed))?;
        u32::try_from(index).ok()
    }

    impl VulkanDevice {
        fn external_memory_fd(&self) -> RhiResult<&ash::khr::external_memory_fd::Device> {
            self.owner
                .external_memory_fd()
                .ok_or(RhiError::Unsupported {
                    operation: "shared textures",
                })
        }

        fn shared_image(&self, descriptor: &TextureDescriptor) -> SharedImage {
            SharedImage {
                resting: resting_layout(descriptor.usage),
                queue_family: self.owner.queue_family_index(),
            }
        }

        pub(in crate::vulkan) fn create_shared_texture_impl(
            &self,
            descriptor: &TextureDescriptor,
        ) -> RhiResult<(TextureHandle, SharedTextureMemory)> {
            let loader = self.external_memory_fd()?;
            let mut native =
                self.create_external_image(descriptor, vk::ExternalMemoryFeatureFlags::EXPORTABLE)?;
            // SAFETY: the image was created by this logical device and is alive in native.
            let requirements =
                unsafe { self.owner.raw().get_image_memory_requirements(native.value) };
            let memory_type_index = memory_type(
                self.owner.memory_properties(),
                requirements.memory_type_bits,
            )
            .ok_or_else(|| invalid("no memory type can hold the shared image"))?;
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE_TYPE);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(native.value);
            let allocate_info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type_index)
                .push_next(&mut export)
                .push_next(&mut dedicated);
            // SAFETY: the chained structures outlive the call, the dedicated image is alive and
            // unbound, and the memory type index comes from the image's requirements.
            let memory = unsafe { self.owner.raw().allocate_memory(&allocate_info, None) }
                .map_err(|error| {
                    resource_error("failed to allocate exportable Vulkan image memory", error)
                })?;
            self.bind_shared_memory(&mut native, memory)?;
            self.rest_shared_image(native.value, self.shared_image(descriptor))?;
            let get_info = vk::MemoryGetFdInfoKHR::default()
                .memory(memory)
                .handle_type(HANDLE_TYPE);
            // SAFETY: the memory was allocated exportable as an opaque file descriptor, and the
            // returned descriptor is a new one this process owns.
            let fd = unsafe { loader.get_memory_fd(&get_info) }
                .map_err(|error| backend_error("failed to export Vulkan image memory", error))?;
            // SAFETY: vkGetMemoryFdKHR returned a fresh descriptor nothing else owns.
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let identity = DeviceIdentity::of(&self.owner);
            let layout = ExportedLayout {
                tag: LAYOUT_TAG,
                device_uuid: identity.device_uuid,
                driver_uuid: identity.driver_uuid,
                allocation_size: requirements.size,
                memory_type_index,
                width: descriptor.size.width,
                height: descriptor.size.height,
                format: descriptor.format.stable_code(),
                usage: descriptor.usage.bits(),
            };
            let handle = lock(&self.textures).insert(Arc::new(native));
            Ok((
                handle,
                SharedTextureMemory {
                    layout: layout.encode(),
                    handle: SharedMemoryHandle::Fd(fd),
                },
            ))
        }

        pub(in crate::vulkan) fn import_shared_texture_impl(
            &self,
            descriptor: &TextureDescriptor,
            memory: SharedTextureMemory,
        ) -> RhiResult<TextureHandle> {
            self.external_memory_fd()?;
            let layout = ExportedLayout::decode(&memory.layout)?;
            layout.check(&DeviceIdentity::of(&self.owner), descriptor)?;
            let fd = memory.handle.into_fd().map_err(|_| {
                invalid("a Vulkan device imports shared memory only as a file descriptor")
            })?;
            let mut native =
                self.create_external_image(descriptor, vk::ExternalMemoryFeatureFlags::IMPORTABLE)?;
            // SAFETY: the image was created by this logical device and is alive in native.
            let requirements =
                unsafe { self.owner.raw().get_image_memory_requirements(native.value) };
            let type_allowed = layout.memory_type_index < 32
                && requirements.memory_type_bits & (1 << layout.memory_type_index) != 0;
            if requirements.size > layout.allocation_size || !type_allowed {
                return Err(invalid("the exported memory cannot hold this image"));
            }
            let mut import = vk::ImportMemoryFdInfoKHR::default()
                .handle_type(HANDLE_TYPE)
                .fd(fd.as_raw_fd());
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(native.value);
            let allocate_info = vk::MemoryAllocateInfo::default()
                .allocation_size(layout.allocation_size)
                .memory_type_index(layout.memory_type_index)
                .push_next(&mut import)
                .push_next(&mut dedicated);
            // SAFETY: the descriptor names memory exported by a device with this device's UUIDs,
            // with the size and type it was exported with, dedicated to an identical image.
            let imported = unsafe { self.owner.raw().allocate_memory(&allocate_info, None) }
                .map_err(|error| backend_error("failed to import Vulkan image memory", error))?;
            // A successful import takes ownership of the descriptor.
            let _ = fd.into_raw_fd();
            self.bind_shared_memory(&mut native, imported)?;
            Ok(lock(&self.textures).insert(Arc::new(native)))
        }

        /// Creates an unbound image whose memory can be exported or imported as an opaque file
        /// descriptor, as `feature` says.
        fn create_external_image(
            &self,
            descriptor: &TextureDescriptor,
            feature: vk::ExternalMemoryFeatureFlags,
        ) -> RhiResult<NativeTexture> {
            validate_texture_descriptor(descriptor, &self.adapter().capabilities)?;
            validate_shared_texture_descriptor(descriptor)?;
            let format = native_format(&self.owner, descriptor.format, "shared texture")?;
            let mut external =
                vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE_TYPE);
            let create_info =
                image::create_info(descriptor, format, false).push_next(&mut external);
            let mut external_format =
                vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE_TYPE);
            let format_info = vk::PhysicalDeviceImageFormatInfo2::default()
                .format(create_info.format)
                .ty(create_info.image_type)
                .tiling(create_info.tiling)
                .usage(create_info.usage)
                .flags(create_info.flags)
                .push_next(&mut external_format);
            let mut external_properties = vk::ExternalImageFormatProperties::default();
            let mut properties =
                vk::ImageFormatProperties2::default().push_next(&mut external_properties);
            // SAFETY: Vulkan 1.1 is the minimum API version; every chained structure outlives
            // this synchronous query of a physical device of the retained instance.
            unsafe {
                self.owner
                    .instance()
                    .raw()
                    .get_physical_device_image_format_properties2(
                        self.owner.physical_device(),
                        &format_info,
                        &mut properties,
                    )
            }
            .map_err(|error| match error {
                vk::Result::ERROR_FORMAT_NOT_SUPPORTED => RhiError::Unsupported {
                    operation: "shared textures of this format and usage",
                },
                error => backend_error("failed to query shared Vulkan image support", error),
            })?;
            let format_properties = properties.image_format_properties;
            let memory_properties = external_properties.external_memory_properties;
            if !memory_properties.external_memory_features.contains(feature)
                || !memory_properties
                    .compatible_handle_types
                    .contains(HANDLE_TYPE)
            {
                return Err(RhiError::Unsupported {
                    operation: "shared textures of this format and usage",
                });
            }
            image::validate_format_properties(
                descriptor,
                &create_info,
                format_properties,
                self.owner.physical_limits(),
            )?;
            // SAFETY: create_info and its chained external-memory structure outlive the call.
            let value = unsafe { self.owner.raw().create_image(&create_info, None) }
                .map_err(|error| resource_error("failed to create a shared Vulkan image", error))?;
            Ok(NativeTexture {
                value,
                allocation: None,
                format,
                descriptor: Arc::new(descriptor.clone()),
                surface_frame: Mutex::new(None),
                required_final_layout: None,
                destroy_image: true,
                shared: None,
                owner: Arc::clone(&self.owner),
            })
        }

        /// Hands `memory` to `native`, which frees it after destroying the image, and binds it.
        fn bind_shared_memory(
            &self,
            native: &mut NativeTexture,
            memory: vk::DeviceMemory,
        ) -> RhiResult<()> {
            native.shared = Some(SharedImageMemory {
                memory,
                resting: resting_layout(native.descriptor.usage),
                owner: Arc::clone(&self.owner),
            });
            // SAFETY: the memory was allocated dedicated to this unbound image with at least its
            // required size, in a memory type its requirements allow.
            unsafe { self.owner.raw().bind_image_memory(native.value, memory, 0) }
                .map_err(|error| resource_error("failed to bind shared Vulkan image memory", error))
        }

        /// Brings a new shared image to its resting layout and releases it to the external queue
        /// family, waiting until the device has done so.
        fn rest_shared_image(&self, image: vk::Image, shared: SharedImage) -> RhiResult<()> {
            let device = self.owner.raw();
            let pool = OwnedCommandPool::new(Arc::clone(&self.owner), shared.queue_family)?;
            let command_buffer = pool.allocate_primary()?;
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            // SAFETY: the command buffer is fresh from a pool only this call uses, and the image is
            // alive and bound. The release follows the transition in a later barrier, as an
            // ownership transfer of a transitioned image must.
            unsafe {
                device
                    .begin_command_buffer(command_buffer, &begin_info)
                    .map_err(|error| {
                        backend_error("failed to begin Vulkan command buffer", error)
                    })?;
                device.cmd_pipeline_barrier(
                    command_buffer,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[initial_barrier(image, shared)],
                );
                device.cmd_pipeline_barrier(
                    command_buffer,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[release_barrier(image, shared)],
                );
                device
                    .end_command_buffer(command_buffer)
                    .map_err(|error| backend_error("failed to end Vulkan command buffer", error))?;
            }
            let fence = OwnedFence::new(Arc::clone(&self.owner))?;
            let command_buffers = [command_buffer];
            let submits = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            // SAFETY: api_gate, held by the caller, provides the queue's external synchronization;
            // the pool, buffer and fence outlive the wait below.
            unsafe {
                device
                    .queue_submit(self.owner.queue(), &submits, fence.value())
                    .map_err(|error| {
                        backend_error("failed to submit Vulkan command buffer", error)
                    })?;
                device
                    .wait_for_fences(&[fence.value()], true, u64::MAX)
                    .map_err(|error| backend_error("failed to wait for a Vulkan fence", error))
            }
        }
    }
}

#[cfg(all(test, unix))]
#[path = "../tests/vulkan/sharing/mod.rs"]
mod tests;
