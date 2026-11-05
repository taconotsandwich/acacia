use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureFormat, TextureHandle, TextureStore};
use acacia_render::ScreenSize;
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor, FrameTargetKind};
#[cfg(feature = "editor-package-acacia-window")]
use acacia_window::{WindowState, Windows};

pub(super) fn sanitize_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

pub(super) fn sync_display_resources(
    world: &mut World,
    width: u32,
    height: u32,
    scale_factor: f64,
) {
    let width = width.max(1);
    let height = height.max(1);
    world.insert_resource(ScreenSize { width, height });

    #[cfg(feature = "editor-package-acacia-window")]
    {
        let scale_factor = sanitize_scale_factor(scale_factor);
        let state = if let Some(state) = world.get_resource_mut::<WindowState>() {
            let resized = state.width != width
                || state.height != height
                || (state.scale_factor - scale_factor).abs() > f64::EPSILON;
            state.width = width;
            state.height = height;
            state.scale_factor = scale_factor;
            state.minimized = false;
            state.resized = resized;
            state.clone()
        } else {
            let state = WindowState {
                width,
                height,
                scale_factor,
                minimized: false,
                resized: true,
                ..WindowState::default()
            };
            world.insert_resource(state.clone());
            state
        };

        if let Some(windows) = world.get_resource_mut::<Windows>() {
            windows.sync_primary_state(&state);
        } else {
            world.insert_resource(Windows::from_primary(state));
        }
    }
    #[cfg(not(feature = "editor-package-acacia-window"))]
    let _ = scale_factor;
}

/// Create an editor-viewport frame target with debug readback enabled.
///
/// Temporarily removes `GpuDevice` and `TextureStore` from the world to satisfy
/// `FrameTargetDescriptor::create(&gpu, &mut textures)`, mirroring the
/// remove/reinsert pattern used by the render pipeline system.
pub(super) fn create_frame_target(world: &mut World, width: u32, height: u32) -> FrameTarget {
    let descriptor = FrameTargetDescriptor::editor_viewport(width, height).with_debug_readback();

    let (gpu, textures) = (
        world.remove_resource::<GpuDevice>(),
        world.remove_resource::<TextureStore>(),
    );

    match (gpu, textures) {
        (Some(gpu), Some(mut textures)) => {
            let target = descriptor.create(&gpu, &mut textures);
            world.insert_resource(gpu);
            world.insert_resource(textures);
            target
        }
        (gpu, textures) => {
            // GPU unavailable: reinsert whatever we removed and return an
            // imported target with a placeholder handle. render() guards on
            // gpu_ready and never reads this texture in that case.
            if let Some(gpu) = gpu {
                world.insert_resource(gpu);
            }
            if let Some(textures) = textures {
                world.insert_resource(textures);
            }
            FrameTarget::imported(
                FrameTargetKind::EditorViewport,
                TextureHandle::PLACEHOLDER,
                width,
                height,
                TextureFormat::Rgba8UnormSrgb,
            )
        }
    }
}
