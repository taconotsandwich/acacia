//! Handing decoded frames to the element that presents them.
//!
//! Everything about *where* a frame lands belongs to acacia-ui: the element
//! carries the dynamic image source its extension attached, paint binds that
//! source's texture, and the source is retired with the element. All this pump
//! does is offer each element's newest decoded frame to its own source and let
//! paint decide whether to take it -- the device it lands on stays paint's,
//! behind the sink.

use acacia_ecs::World;
use acacia_ui::UiDocumentStore;
use acacia_ui_paint::{UiDynamicFrame, UiDynamicFrameSink};

use crate::instance::VideoState;

use super::UiVideoStreams;

/// Offer every element's newest decoded frame to its dynamic image source.
/// Registered as a frame pump, so paint calls it once per frame during upload.
pub fn video_ui_bind_pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    let resources = world.resources();
    let (Some(state), Some(streams), Some(store)) = (
        resources.borrow::<VideoState>(),
        resources.borrow::<UiVideoStreams>(),
        resources.borrow::<UiDocumentStore>(),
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
        if sink.uploaded_revision(id) == Some(revision) {
            continue;
        }
        let rgba = match frame.to_rgba8() {
            Ok(rgba) => rgba,
            Err(error) => {
                tracing::warn!(%error, "failed to convert video frame for upload");
                continue;
            }
        };
        if let Err(error) = sink.submit(
            id,
            UiDynamicFrame {
                width: frame.width,
                height: frame.height,
                revision,
                pixels: &rgba,
            },
        ) {
            tracing::warn!(%error, "failed to upload a video frame");
        }
    }
}
