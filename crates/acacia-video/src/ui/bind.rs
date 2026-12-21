use acacia_ecs::World;
use acacia_ui_mount::UIDocumentStore;
use acacia_ui_paint::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicFrameSink, UIDynamicNv12Frame, UIDynamicPlanarFrame,
};

use super::VideoUIScratch;
use super::scratch::UploadedFrame;
use crate::decode::{FramePayload, compose};
use crate::instance::VideoState;

/// Offer changed planar frames through paint's single dynamic-source sink.
pub fn video_ui_bind_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let (Some(state), Some(scratch)) = (
        world.get_resource::<VideoState>(),
        world.get_resource::<VideoUIScratch>(),
    ) else {
        return;
    };
    let store = world.get_resource::<UIDocumentStore>();
    let mut uploads = scratch
        .uploads
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    uploads.frames.retain(|id, _| scratch.showing_picture.contains_key(id));
    for (id, &source) in &scratch.showing_picture {
        let Some(presented) = state.sessions.get(id).and_then(|session| session.presented()) else {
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
        let Ok(node) = instance.resolve(world, element.element) else {
            continue;
        };
        let box_size = instance
            .layout_rect(world, node)
            .map(|layout| [layout.width, layout.height])
            .unwrap_or(display);
        let Ok(style) = instance.image_style(world, element.element) else {
            continue;
        };
        let coded_transform = compose(
            frame.geometry.sample_transform(coded),
            state
                .presentation(id)
                .image_layout(style)
                .sample_transform(display, box_size),
        );
        let (upload_width, upload_height, transform) = match &frame.payload {
            FramePayload::Yuv420Planar(_) => (frame.width, frame.height, coded_transform),
            FramePayload::GpuNv12(gpu) => upload_extent_and_transform(
                [frame.width, frame.height],
                [gpu.frame.width, gpu.frame.height],
                coded_transform,
            ),
        };
        let (unchanged, revision) =
            resolve_upload_revision(&mut uploads, id, snapshot.generation, presented.revision, transform);
        if unchanged && sink.uploaded_revision(source) == Some(revision) {
            if let FramePayload::GpuNv12(gpu) = &frame.payload {
                gpu.consumer.mark_lent(gpu.frame.generation);
            }
            continue;
        }
        let payload = match &frame.payload {
            FramePayload::Yuv420Planar(planes) => UIDynamicFramePayload::Yuv420Planar(UIDynamicPlanarFrame {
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
            FramePayload::GpuNv12(gpu) => UIDynamicFramePayload::Nv12(UIDynamicNv12Frame {
                frame: &gpu.frame,
                consumer: &gpu.consumer,
                yuv_conversion_matrix: frame.color.yuv_conversion_matrix(),
                gamut_conversion_matrix: frame.color.gamut_conversion_matrix(),
                src_transfer_function: frame.color.src_transfer_function(),
                sample_transform: transform,
            }),
        };
        let outcome = sink
            .submit(
                source,
                UIDynamicFrame {
                    width: upload_width,
                    height: upload_height,
                    revision,
                    payload,
                },
            )
            .map_err(crate::error::VideoPresentationError::from);
        if outcome.is_err() {
            uploads.frames.remove(id);
        }
        uploads.outcomes.push((id.clone(), snapshot.generation, outcome));
    }
}

pub(super) fn resolve_upload_revision(
    uploads: &mut super::scratch::Uploads,
    id: &crate::instance::VideoSurfaceId,
    generation: u32,
    source_revision: u64,
    transform: [f32; 6],
) -> (bool, u64) {
    let unchanged = uploads.frames.get(id).is_some_and(|last| {
        last.generation == generation && last.source_revision == source_revision && last.transform == transform
    });
    if !unchanged {
        let revision = match uploads
            .frames
            .get(id)
            .filter(|last| last.generation == generation && last.source_revision == source_revision)
        {
            Some(last) => last.revision,
            None => {
                uploads.next_revision = uploads.next_revision.wrapping_add(1);
                uploads.next_revision
            }
        };
        uploads.frames.insert(
            id.clone(),
            UploadedFrame {
                generation,
                source_revision,
                transform,
                revision,
            },
        );
    }
    (unchanged, uploads.frames[id].revision)
}

pub(super) fn upload_extent_and_transform(
    frame_size: [u32; 2],
    backing_size: [u32; 2],
    coded_transform: [f32; 6],
) -> (u32, u32, [f32; 6]) {
    let backing = [backing_size[0].max(1) as f32, backing_size[1].max(1) as f32];
    let transform = if backing_size[0] != frame_size[0] || backing_size[1] != frame_size[1] {
        compose(
            [
                frame_size[0] as f32 / backing[0],
                0.0,
                0.0,
                frame_size[1] as f32 / backing[1],
                0.0,
                0.0,
            ],
            coded_transform,
        )
    } else {
        coded_transform
    };
    (backing_size[0], backing_size[1], transform)
}
