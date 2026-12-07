use ash::vk;

use super::BufferResource;
use crate::tests::gpu_or_skip;

#[test]
fn buffer_resource_destroy_clears_buffer_and_memory_handles() {
    let Some(device) = gpu_or_skip() else {
        return;
    };
    let interop = device.vulkan_interop().expect("native Vulkan interop");
    let mut buffer = BufferResource::create(
        interop.instance(),
        interop.device(),
        interop.physical_device(),
        256,
        vk::BufferUsageFlags::TRANSFER_DST,
        None,
    )
    .expect("host-visible staging buffer allocates");
    assert_ne!(buffer.buffer, vk::Buffer::null());

    buffer.destroy(interop.device());
    assert_eq!(buffer.buffer, vk::Buffer::null());
    assert_eq!(buffer.memory, vk::DeviceMemory::null());
}
