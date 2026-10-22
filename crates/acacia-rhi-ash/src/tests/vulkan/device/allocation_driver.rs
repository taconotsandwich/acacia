use std::{cell::RefCell, collections::HashSet, ffi::c_void, sync::Arc};

use ash::vk;

use super::super::{DeviceOwner, VulkanDevice};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    None,
    Allocate,
    BindBuffer,
    BindImage,
    Map,
    Flush,
    Invalidate,
}

pub(super) struct State {
    native: ash::DeviceFnV1_0,
    properties: vk::PFN_vkGetPhysicalDeviceProperties,
    pub fault: Fault,
    pub error: vk::Result,
    pub confirmed_loss: bool,
    pub allocation_calls: usize,
    pub waits: usize,
    pub maps: usize,
    pub unmaps: usize,
    pub fault_hits: usize,
    pub buffers: usize,
    pub images: usize,
    pub destroyed_device: bool,
    pub destroyed_with_blocks: bool,
    pub blocks: HashSet<vk::DeviceMemory>,
    mapped: HashSet<vk::DeviceMemory>,
    block_limit: Option<u32>,
}

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

pub(super) fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| f(state.borrow_mut().as_mut().unwrap()))
}

fn fail(fault: Fault) -> Option<vk::Result> {
    state(|state| {
        if state.fault == fault {
            state.fault_hits += 1;
            Some(state.error)
        } else {
            None
        }
    })
}

pub(super) fn install(device: &mut VulkanDevice, block_limit: Option<u32>) {
    let owner = Arc::get_mut(&mut device.owner).unwrap();
    assert_eq!(owner.memory_statistics().unwrap().allocations, 0);
    drop(owner.allocator.take());
    let native = owner.device.fp_v1_0().clone();
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            native: native.clone(),
            properties: owner
                .instance
                .raw()
                .fp_v1_0()
                .get_physical_device_properties,
            fault: Fault::None,
            error: vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
            confirmed_loss: false,
            allocation_calls: 0,
            waits: 0,
            maps: 0,
            unmaps: 0,
            fault_hits: 0,
            buffers: 0,
            images: 0,
            destroyed_device: false,
            destroyed_with_blocks: false,
            blocks: HashSet::new(),
            mapped: HashSet::new(),
            block_limit,
        })
    });
    let mut functions = native;
    functions.allocate_memory = allocate;
    functions.free_memory = free;
    functions.bind_buffer_memory = bind_buffer;
    functions.bind_image_memory = bind_image;
    functions.map_memory = map;
    functions.unmap_memory = unmap;
    functions.flush_mapped_memory_ranges = flush;
    functions.invalidate_mapped_memory_ranges = invalidate;
    functions.device_wait_idle = wait;
    functions.destroy_device = destroy;
    functions.create_buffer = create_buffer;
    functions.destroy_buffer = destroy_buffer;
    functions.create_image = create_image;
    functions.destroy_image = destroy_image;
    owner.device = ash::Device::from_parts_1_3(
        owner.device.handle(),
        functions,
        owner.device.fp_v1_1().clone(),
        owner.device.fp_v1_2().clone(),
        owner.device.fp_v1_3().clone(),
    );
    rebuild_allocator(owner);
}

fn rebuild_allocator(owner: &mut DeviceOwner) {
    let instance = owner.instance.raw();
    let mut functions = instance.fp_v1_0().clone();
    functions.get_physical_device_properties = properties;
    let routed = ash::Instance::from_parts_1_3(
        instance.handle(),
        functions,
        instance.fp_v1_1().clone(),
        instance.fp_v1_3().clone(),
    );
    let mut info = vk_mem::AllocatorCreateInfo::new(&routed, &owner.device, owner.physical_device);
    info.vulkan_api_version = owner.api_version;
    // SAFETY: the routed table forwards to this live device; VMA copies function pointers and
    // retains native handles, not references to the temporary ash dispatch wrapper.
    owner.allocator = Some(unsafe { vk_mem::Allocator::new(info).unwrap() });
}

unsafe extern "system" fn properties(
    device: vk::PhysicalDevice,
    output: *mut vk::PhysicalDeviceProperties,
) {
    unsafe { state(|s| s.properties)(device, output) };
    if let Some(limit) = state(|s| s.block_limit) {
        unsafe {
            (*output).limits.max_memory_allocation_count = limit;
        }
    }
}

unsafe extern "system" fn allocate(
    device: vk::Device,
    info: *const vk::MemoryAllocateInfo<'_>,
    callbacks: *const vk::AllocationCallbacks<'_>,
    output: *mut vk::DeviceMemory,
) -> vk::Result {
    state(|s| s.allocation_calls += 1);
    if let Some(error) = fail(Fault::Allocate) {
        return error;
    }
    let result = unsafe { state(|s| s.native.allocate_memory)(device, info, callbacks, output) };
    if result == vk::Result::SUCCESS {
        state(|s| {
            s.blocks.insert(unsafe { *output });
        });
    }
    result
}

unsafe extern "system" fn free(
    device: vk::Device,
    memory: vk::DeviceMemory,
    callbacks: *const vk::AllocationCallbacks<'_>,
) {
    state(|s| {
        s.blocks.remove(&memory);
        // Freeing mapped memory unmaps it, and VMA frees blocks it keeps mapped.
        if s.mapped.remove(&memory) {
            s.unmaps += 1;
        }
    });
    unsafe { state(|s| s.native.free_memory)(device, memory, callbacks) };
}

unsafe extern "system" fn bind_buffer(
    device: vk::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    offset: u64,
) -> vk::Result {
    if let Some(error) = fail(Fault::BindBuffer) {
        return error;
    }
    unsafe { state(|s| s.native.bind_buffer_memory)(device, buffer, memory, offset) }
}

unsafe extern "system" fn bind_image(
    device: vk::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
    offset: u64,
) -> vk::Result {
    if let Some(error) = fail(Fault::BindImage) {
        return error;
    }
    unsafe { state(|s| s.native.bind_image_memory)(device, image, memory, offset) }
}

unsafe extern "system" fn map(
    device: vk::Device,
    memory: vk::DeviceMemory,
    offset: u64,
    size: u64,
    flags: vk::MemoryMapFlags,
    output: *mut *mut c_void,
) -> vk::Result {
    if let Some(error) = fail(Fault::Map) {
        return error;
    }
    let result =
        unsafe { state(|s| s.native.map_memory)(device, memory, offset, size, flags, output) };
    if result == vk::Result::SUCCESS {
        state(|s| {
            s.mapped.insert(memory);
            s.maps += 1;
        });
    }
    result
}

unsafe extern "system" fn unmap(device: vk::Device, memory: vk::DeviceMemory) {
    state(|s| {
        s.mapped.remove(&memory);
        s.unmaps += 1;
    });
    unsafe { state(|s| s.native.unmap_memory)(device, memory) };
}

unsafe extern "system" fn flush(
    device: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange<'_>,
) -> vk::Result {
    if let Some(error) = fail(Fault::Flush) {
        return error;
    }
    unsafe { state(|s| s.native.flush_mapped_memory_ranges)(device, count, ranges) }
}

unsafe extern "system" fn invalidate(
    device: vk::Device,
    count: u32,
    ranges: *const vk::MappedMemoryRange<'_>,
) -> vk::Result {
    if let Some(error) = fail(Fault::Invalidate) {
        return error;
    }
    unsafe { state(|s| s.native.invalidate_mapped_memory_ranges)(device, count, ranges) }
}

unsafe extern "system" fn wait(device: vk::Device) -> vk::Result {
    state(|s| s.waits += 1);
    if state(|s| s.confirmed_loss) {
        return vk::Result::ERROR_DEVICE_LOST;
    }
    unsafe { state(|s| s.native.device_wait_idle)(device) }
}

unsafe extern "system" fn destroy(
    device: vk::Device,
    callbacks: *const vk::AllocationCallbacks<'_>,
) {
    state(|s| {
        s.destroyed_device = true;
        s.destroyed_with_blocks = !s.blocks.is_empty();
    });
    unsafe { state(|s| s.native.destroy_device)(device, callbacks) };
}

unsafe extern "system" fn create_buffer(
    device: vk::Device,
    info: *const vk::BufferCreateInfo<'_>,
    callbacks: *const vk::AllocationCallbacks<'_>,
    output: *mut vk::Buffer,
) -> vk::Result {
    let result = unsafe { state(|s| s.native.create_buffer)(device, info, callbacks, output) };
    if result == vk::Result::SUCCESS {
        state(|s| s.buffers += 1);
    }
    result
}

unsafe extern "system" fn destroy_buffer(
    device: vk::Device,
    buffer: vk::Buffer,
    callbacks: *const vk::AllocationCallbacks<'_>,
) {
    state(|s| s.buffers -= 1);
    unsafe { state(|s| s.native.destroy_buffer)(device, buffer, callbacks) };
}

unsafe extern "system" fn create_image(
    device: vk::Device,
    info: *const vk::ImageCreateInfo<'_>,
    callbacks: *const vk::AllocationCallbacks<'_>,
    output: *mut vk::Image,
) -> vk::Result {
    let result = unsafe { state(|s| s.native.create_image)(device, info, callbacks, output) };
    if result == vk::Result::SUCCESS {
        state(|s| s.images += 1);
    }
    result
}

unsafe extern "system" fn destroy_image(
    device: vk::Device,
    image: vk::Image,
    callbacks: *const vk::AllocationCallbacks<'_>,
) {
    state(|s| s.images -= 1);
    unsafe { state(|s| s.native.destroy_image)(device, image, callbacks) };
}

pub(super) fn assert_shutdown() {
    state(|s| {
        assert!(s.destroyed_device);
        assert!(!s.destroyed_with_blocks);
        assert!(s.blocks.is_empty());
        assert_eq!(s.maps, s.unmaps);
        assert_eq!((s.buffers, s.images), (0, 0));
    });
}
