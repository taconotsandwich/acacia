use acacia_ecs::World;
use acacia_ui_mount::UiDocumentStore;
use acacia_ui_paint::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFrameSink, UiDynamicPlanarFrame,
};

use super::VideoUiScratch;
use super::scratch::UploadedFrame;
use crate::decode::{FramePayload, compose};
use crate::instance::VideoState;

/// Offer changed planar frames through paint's single dynamic-source sink.
pub fn video_ui_bind_pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    let (Some(state), Some(scratch)) = (
        world.get_resource::<VideoState>(),
        world.get_resource::<VideoUiScratch>(),
    ) else {
        return;
    };
    let store = world.get_resource::<UiDocumentStore>();
    let mut uploads = scratch
        .uploads
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    uploads
        .frames
        .retain(|id, _| scratch.showing_picture.contains_key(id));
    for (id, &source) in &scratch.showing_picture {
        let Some(presented) = state
            .sessions
            .get(id)
            .and_then(|session| session.presented())
        else {
            continue;
        };
        let Some(snapshot) = state.snapshot(id.token()) else {
            continue;
        };
        let frame = presented.frame;
        let coded = [frame.width as f32, frame.height as f32];
        let display = frame.geometry.display_size(coded);
        let Some(element) = scratch.elements.get(id) else {
            continue;
        };
        let Some(instance) = store.as_deref().and_then(|store| store.get(element.canvas)) else {
            continue;
        };
        let Ok(node) = instance.resolve(element.element) else {
            continue;
        };
        let box_size = instance
            .layout_rect(node)
            .map(|layout| [layout.width, layout.height])
            .unwrap_or(display);
        let Ok(style) = instance.image_style(element.element) else {
            continue;
        };
        let transform = compose(
            frame.geometry.sample_transform(coded),
            state
                .presentation(id)
                .image_layout(style)
                .sample_transform(display, box_size),
        );
        let unchanged = uploads.frames.get(id).is_some_and(|last| {
            last.generation == snapshot.generation
                && last.source_revision == presented.revision
                && last.transform == transform
        });
        if !unchanged {
            let revision = match uploads.frames.get(id).filter(|last| {
                last.generation == snapshot.generation && last.source_revision == presented.revision
            }) {
                Some(last) => last.revision,
                None => {
                    uploads.next_revision = uploads.next_revision.wrapping_add(1);
                    uploads.next_revision
                }
            };
            uploads.frames.insert(
                id.clone(),
                UploadedFrame {
                    generation: snapshot.generation,
                    source_revision: presented.revision,
                    transform,
                    revision,
                },
            );
        }
        let revision = uploads.frames[id].revision;
        if unchanged && sink.uploaded_revision(source) == Some(revision) {
            continue;
        }
        let FramePayload::Yuv420Planar(planes) = &frame.payload;
        let outcome = sink
            .submit(
                source,
                UiDynamicFrame {
                    width: frame.width,
                    height: frame.height,
                    revision,
                    payload: UiDynamicFramePayload::Yuv420Planar(UiDynamicPlanarFrame {
                        y: &planes.y,
                        u: &planes.u,
                        v: &planes.v,
                        y_stride: planes.y_stride,
                        uv_stride: planes.uv_stride,
                        yuv_conversion_matrix: frame.color.yuv_conversion_matrix(),
                        gamut_conversion_matrix: frame.color.gamut_conversion_matrix(),
                        src_transfer_function: frame.color.src_transfer_function(),
                        sample_transform: transform,
                    }),
                },
            )
            .map_err(|error| format!("the GPU refused a video frame: {error}"));
        if outcome.is_err() {
            uploads.frames.remove(id);
        }
        uploads
            .outcomes
            .push((id.clone(), snapshot.generation, outcome));
    }
}
