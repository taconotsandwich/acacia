use std::ptr;

use ash::vk;

use super::error::{SessionError, vk_error};

pub(super) struct ImageResource {
    pub(super) image: vk::Image,
    views: Vec<vk::ImageView>,
    memory: vk::DeviceMemory,
}

impl ImageResource {
    pub(super) fn create(
        instance: &ash::Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        create_info: &vk::ImageCreateInfo<'_>,
        view_infos: impl FnOnce(vk::Image) -> Vec<vk::ImageViewCreateInfo<'static>>,
    ) -> Result<Self, SessionError> {
        // SAFETY: `create_info` and its pNext chain are alive for the call; the
        // returned image is owned by the resource being constructed.
        let image = unsafe { device.create_image(create_info, None) }
            .map_err(|result| vk_error("vkCreateImage", result))?;
        let info = vk::ImageMemoryRequirementsInfo2::default().image(image);
        let mut dedicated_requirements = vk::MemoryDedicatedRequirements::default();
        let mut requirements =
            vk::MemoryRequirements2::default().push_next(&mut dedicated_requirements);
        // SAFETY: `image` was just created on this logical device, and the
        // writable requirements chain remains alive for the call.
        unsafe { device.get_image_memory_requirements2(&info, &mut requirements) };
        let requirements = requirements.memory_requirements;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let dedicated = (dedicated_requirements.requires_dedicated_allocation != vk::FALSE)
            .then_some(&mut dedicated);
        let allocation = allocate_memory_with_dedicated(
            instance,
            device,
            physical_device,
            requirements,
            vk::MemoryPropertyFlags::empty(),
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
            dedicated,
        );
        let (memory, _) = match allocation {
            Ok(allocation) => allocation,
            Err(error) => {
                // SAFETY: the image is owned here and has not been bound or used.
                unsafe { device.destroy_image(image, None) };
                return Err(error);
            }
        };
        // SAFETY: the allocation satisfies the image's size, alignment, and
        // memory-type bits, offset zero is aligned, and any required dedicated
        // association names this exact image.
        if let Err(result) = unsafe { device.bind_image_memory(image, memory, 0) } {
            // SAFETY: neither object escaped and no queue has observed them.
            unsafe {
                device.free_memory(memory, None);
                device.destroy_image(image, None);
            }
            return Err(vk_error("vkBindImageMemory", result));
        }
        let mut views = Vec::new();
        for view_create_info in view_infos(image) {
            // SAFETY: the image is live and each view range and format was
            // derived from the format properties returned for that image.
            match unsafe { device.create_image_view(&view_create_info, None) } {
                Ok(view) => views.push(view),
                Err(result) => {
                    // SAFETY: all views, the image, and its allocation are
                    // private to this failed construction and are idle.
                    unsafe {
                        for view in views {
                            device.destroy_image_view(view, None);
                        }
                        device.destroy_image(image, None);
                        device.free_memory(memory, None);
                    }
                    return Err(vk_error("vkCreateImageView", result));
                }
            }
        }
        Ok(Self {
            image,
            views,
            memory,
        })
    }

    pub(super) fn view(&self, index: usize) -> Option<vk::ImageView> {
        self.views.get(index).copied()
    }

    pub(super) fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: the session waits for its fence before normal destruction;
        // each non-null handle was created by this device and is destroyed once.
        unsafe {
            for view in self.views.drain(..) {
                device.destroy_image_view(view, None);
            }
            if self.image != vk::Image::null() {
                device.destroy_image(self.image, None);
                self.image = vk::Image::null();
            }
            if self.memory != vk::DeviceMemory::null() {
                device.free_memory(self.memory, None);
                self.memory = vk::DeviceMemory::null();
            }
        }
    }
}

pub(super) struct BufferResource {
    pub(super) buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    pub(super) capacity: vk::DeviceSize,
    allocation_size: vk::DeviceSize,
    coherent: bool,
}

impl BufferResource {
    pub(super) fn create(
        instance: &ash::Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        size: vk::DeviceSize,
        usage: vk::BufferUsageFlags,
        video_profiles: Option<&[vk::VideoProfileInfoKHR<'_>]>,
    ) -> Result<Self, SessionError> {
        let mut create_info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let mut profile_list = vk::VideoProfileListInfoKHR::default();
        if let Some(video_profiles) = video_profiles {
            // Buffers used as video-decode sources are profile-dependent;
            // Vulkan requires their supported profiles in the create chain.
            profile_list = profile_list.profiles(video_profiles);
            create_info = create_info.push_next(&mut profile_list);
        }
        // SAFETY: the create info has no dangling pointers; the returned
        // buffer is owned by this resource.
        let buffer = unsafe { device.create_buffer(&create_info, None) }
            .map_err(|result| vk_error("vkCreateBuffer", result))?;
        let info = vk::BufferMemoryRequirementsInfo2::default().buffer(buffer);
        let mut dedicated_requirements = vk::MemoryDedicatedRequirements::default();
        let mut requirements =
            vk::MemoryRequirements2::default().push_next(&mut dedicated_requirements);
        // SAFETY: `buffer` belongs to `device`, and the writable requirements
        // chain remains alive for the call.
        unsafe { device.get_buffer_memory_requirements2(&info, &mut requirements) };
        let requirements = requirements.memory_requirements;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(buffer);
        let dedicated = (dedicated_requirements.requires_dedicated_allocation != vk::FALSE)
            .then_some(&mut dedicated);
        let allocation = allocate_memory_with_dedicated(
            instance,
            device,
            physical_device,
            requirements,
            vk::MemoryPropertyFlags::HOST_VISIBLE,
            vk::MemoryPropertyFlags::HOST_COHERENT | vk::MemoryPropertyFlags::HOST_CACHED,
            dedicated,
        );
        let (memory, flags) = match allocation {
            Ok(allocation) => allocation,
            Err(error) => {
                // SAFETY: this private buffer was never bound or submitted.
                unsafe { device.destroy_buffer(buffer, None) };
                return Err(error);
            }
        };
        // SAFETY: the allocation satisfies this buffer's requirements, and any
        // required dedicated association names this exact buffer.
        if let Err(result) = unsafe { device.bind_buffer_memory(buffer, memory, 0) } {
            // SAFETY: the private buffer and memory have not reached a queue.
            unsafe {
                device.free_memory(memory, None);
                device.destroy_buffer(buffer, None);
            }
            return Err(vk_error("vkBindBufferMemory", result));
        }
        Ok(Self {
            buffer,
            memory,
            capacity: size,
            allocation_size: requirements.size,
            coherent: flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT),
        })
    }

    pub(super) fn write(
        &self,
        device: &ash::Device,
        bytes: &[u8],
        padded_len: usize,
    ) -> Result<(), SessionError> {
        if padded_len as u64 > self.capacity || bytes.len() > padded_len {
            return Err(SessionError::InvalidSubmission(format!(
                "{} packet bytes with padded length {padded_len} exceed {}-byte bitstream buffer",
                bytes.len(),
                self.capacity
            )));
        }
        // SAFETY: the allocation is HOST_VISIBLE, the requested map range is
        // within it, and no queue reads this reusable buffer while it is mapped.
        let mapped = unsafe {
            device.map_memory(
                self.memory,
                0,
                self.allocation_size,
                vk::MemoryMapFlags::empty(),
            )
        }
        .map_err(|result| vk_error("vkMapMemory(bitstream)", result))?;
        // SAFETY: the mapped pointer covers at least `padded_len` bytes; zeroing
        // padding makes aligned bytes outside the packet deterministic, and the
        // source and destination do not overlap.
        unsafe {
            ptr::write_bytes(mapped.cast::<u8>(), 0, padded_len);
            ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast::<u8>(), bytes.len());
        }
        let flush_result = if self.coherent {
            Ok(())
        } else {
            let range = vk::MappedMemoryRange::default()
                .memory(self.memory)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            // SAFETY: the whole mapped allocation is a valid flush range and
            // VK_WHOLE_SIZE satisfies the non-coherent atom tail rule.
            unsafe { device.flush_mapped_memory_ranges(&[range]) }
                .map_err(|result| vk_error("vkFlushMappedMemoryRanges(bitstream)", result))
        };
        // SAFETY: this call balances the successful map above.
        unsafe { device.unmap_memory(self.memory) };
        flush_result
    }

    pub(super) fn read(
        &self,
        device: &ash::Device,
        byte_len: usize,
    ) -> Result<Vec<u8>, SessionError> {
        if byte_len as u64 > self.capacity {
            return Err(SessionError::InvalidSubmission(format!(
                "readback length {byte_len} exceeds {}-byte buffer",
                self.capacity
            )));
        }
        // SAFETY: the allocation is HOST_VISIBLE, the decode fence is signaled,
        // and the requested range is inside the allocation.
        let mapped = unsafe {
            device.map_memory(
                self.memory,
                0,
                self.allocation_size,
                vk::MemoryMapFlags::empty(),
            )
        }
        .map_err(|result| vk_error("vkMapMemory(readback)", result))?;
        let invalidate_result = if self.coherent {
            Ok(())
        } else {
            let range = vk::MappedMemoryRange::default()
                .memory(self.memory)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            // SAFETY: the mapped whole-allocation range is valid and the fence
            // made the transfer write available before this invalidation.
            unsafe { device.invalidate_mapped_memory_ranges(&[range]) }
                .map_err(|result| vk_error("vkInvalidateMappedMemoryRanges(readback)", result))
        };
        let bytes = invalidate_result.map(|()| {
            // SAFETY: the mapped allocation contains `byte_len` initialized
            // bytes written by the copy command, and the Vec takes an owned copy.
            unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), byte_len) }.to_vec()
        });
        // SAFETY: this call balances the successful map above.
        unsafe { device.unmap_memory(self.memory) };
        bytes
    }

    pub(super) fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: the session ensures no submitted command is using this
        // resource; handles are device-owned and cleared after one destruction.
        unsafe {
            if self.buffer != vk::Buffer::null() {
                device.destroy_buffer(self.buffer, None);
                self.buffer = vk::Buffer::null();
            }
            if self.memory != vk::DeviceMemory::null() {
                device.free_memory(self.memory, None);
                self.memory = vk::DeviceMemory::null();
            }
        }
    }
}

pub(super) fn allocate_memory(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    requirements: vk::MemoryRequirements,
    required: vk::MemoryPropertyFlags,
    preferred: vk::MemoryPropertyFlags,
) -> Result<(vk::DeviceMemory, vk::MemoryPropertyFlags), SessionError> {
    allocate_memory_with_dedicated(
        instance,
        device,
        physical_device,
        requirements,
        required,
        preferred,
        None,
    )
}

fn allocate_memory_with_dedicated(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    requirements: vk::MemoryRequirements,
    required: vk::MemoryPropertyFlags,
    preferred: vk::MemoryPropertyFlags,
    dedicated: Option<&mut vk::MemoryDedicatedAllocateInfo<'_>>,
) -> Result<(vk::DeviceMemory, vk::MemoryPropertyFlags), SessionError> {
    // SAFETY: the physical-device handle belongs to the live instance.
    let properties = unsafe { instance.get_physical_device_memory_properties(physical_device) };
    let selected = (0..properties.memory_type_count)
        .filter(|index| requirements.memory_type_bits & (1_u32 << index) != 0)
        .filter_map(|index| {
            let flags = properties.memory_types[index as usize].property_flags;
            flags.contains(required).then_some((index, flags))
        })
        .max_by_key(|(_, flags)| (*flags & preferred).as_raw().count_ones())
        .ok_or_else(|| {
            SessionError::Unsupported(format!(
                "no memory type satisfies bits {:#x} with required flags {required:?}",
                requirements.memory_type_bits
            ))
        })?;
    let mut allocate_info = vk::MemoryAllocateInfo::default()
        .allocation_size(requirements.size)
        .memory_type_index(selected.0);
    if let Some(dedicated) = dedicated {
        allocate_info = allocate_info.push_next(dedicated);
    }
    // SAFETY: the memory type came from this physical device and the allocation
    // size is the exact Vulkan resource requirement. When present, the
    // dedicated-allocation association names the resource that required it.
    let memory = unsafe { device.allocate_memory(&allocate_info, None) }
        .map_err(|result| vk_error("vkAllocateMemory", result))?;
    Ok((memory, selected.1))
}
