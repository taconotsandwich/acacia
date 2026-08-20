use super::*;

#[test]
fn submit_seam_accessor_returns_the_frame_synchronization() {
    let frames = SurfaceFrameTable::new();
    let surface = SurfaceHandle::from_parts(0, 1).expect("generation is nonzero");
    let texture = TextureHandle::from_parts(0, 1).expect("generation is nonzero");
    let expected = SurfaceFrameSynchronization {
        image_available: vk::Semaphore::null(),
        rendering_finished: vk::Semaphore::null(),
        completion_fence: vk::Fence::null(),
        texture,
        required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
    };
    let token = frames.insert(NativeSurfaceFrame {
        surface,
        texture,
        image_index: 0,
        swapchain: vk::SwapchainKHR::null(),
        synchronization: expected,
    });

    assert_eq!(
        surface_frame_synchronization(&frames, token).unwrap(),
        expected
    );
}
