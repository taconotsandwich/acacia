use super::*;
use crate::vulkan::live_device::live_adapter;
use acacia_rhi::GraphicsFeatures;
use ash::vk::Handle as _;

#[test]
fn finalize_surface_frame_checks_surface_and_texture_identity() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    if device.ensure_surface_support().is_err() {
        return;
    }
    let surface = acacia_rhi::SurfaceHandle::from_parts(1, 1).unwrap();
    let other_surface = acacia_rhi::SurfaceHandle::from_parts(2, 1).unwrap();
    let texture = TextureHandle::from_parts(1, 1).unwrap();
    let other_texture = TextureHandle::from_parts(2, 1).unwrap();
    let token = device.surface_frames.insert(NativeSurfaceFrame {
        surface,
        texture,
        image_index: 0,
        acquire_slot: 0,
        swapchain: vk::SwapchainKHR::from_raw(1),
        synchronization: SurfaceFrameSynchronization {
            image_available: vk::Semaphore::null(),
            rendering_finished: vk::Semaphore::null(),
            texture,
            required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
        },
        submission: FrameSubmissionState::Acquired,
    });

    let mismatched_texture = SurfaceFrame {
        surface,
        texture: other_texture,
        token,
        info: acacia_rhi::SurfaceFrameInfo {
            width: 64,
            height: 64,
            format: acacia_rhi::TextureFormat::Bgra8Unorm,
            suboptimal: false,
        },
    };
    assert!(matches!(
        device.finalize_surface_frame_impl(&mismatched_texture),
        Err(RhiError::InvalidDescriptor {
            object: "surface frame",
            ..
        })
    ));

    let mismatched_surface = SurfaceFrame {
        surface: other_surface,
        texture,
        token,
        info: mismatched_texture.info,
    };
    assert!(matches!(
        device.finalize_surface_frame_impl(&mismatched_surface),
        Err(RhiError::InvalidDescriptor {
            object: "surface frame",
            ..
        })
    ));

    let matching = SurfaceFrame {
        surface,
        texture,
        token,
        info: mismatched_texture.info,
    };
    assert!(!matches!(
        device.finalize_surface_frame_impl(&matching),
        Err(RhiError::InvalidDescriptor {
            object: "surface frame",
            ..
        })
    ));
}
