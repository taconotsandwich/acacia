//! Handing decoded frames to the element that presents them.
//!
//! Everything about *where* a frame lands now belongs to acacia-ui: the element
//! carries the dynamic image source its extension attached, paint binds that
//! source's texture, and the source is retired with the element. All this
//! system does is offer each element's newest decoded frame to its own source
//! and let paint decide whether to take it.

use acacia_ecs::World;
use acacia_ui::UiDocumentStore;
use acacia_ui_paint::{UiDynamicFrame, UiDynamicImageSources, UiGpuBuffers, UiPipelineRes};

use crate::instance::VideoState;

use super::UiVideoStreams;

/// PreRender: offer every element's newest decoded frame to its dynamic image
/// source.
pub fn video_ui_bind_system(world: &mut World) {
    let resources = world.resources();
    let (Some(state), Some(streams), Some(store), Some(sources)) = (
        resources.borrow::<VideoState>(),
        resources.borrow::<UiVideoStreams>(),
        resources.borrow::<UiDocumentStore>(),
        resources.borrow::<UiDynamicImageSources>(),
    ) else {
        return;
    };
    let (Some(gpu), Some(pipeline_res), Some(mut buffers)) = (
        resources.borrow::<acacia_gpu::GpuDevice>(),
        resources.borrow::<UiPipelineRes>(),
        resources.borrow_mut::<UiGpuBuffers>(),
    ) else {
        return;
    };

    for (&(entity, node), pb) in &state.playbacks {
        if pb.clip.get().is_none() {
            continue;
        }
        let Some((frame, revision)) = streams.current_with_revision((entity, node)) else {
            continue;
        };
        // The element is the only thing that says where this frame goes. One
        // that unmounted has no instance and no source, so its last decoded
        // frame is simply dropped instead of landing on whatever took its
        // place.
        let Some(instance) = store.get(entity) else {
            continue;
        };
        if node as usize >= instance.node_count() {
            continue;
        }
        let Some(id) = instance.dynamic_image_at(node) else {
            continue;
        };
        if let Err(error) = buffers.submit_dynamic_frame(
            &gpu,
            &pipeline_res,
            &sources,
            id,
            UiDynamicFrame {
                width: frame.width,
                height: frame.height,
                revision,
                pixels: &frame.rgba,
            },
        ) {
            tracing::warn!(%error, "failed to upload a video frame");
        }
    }
}
