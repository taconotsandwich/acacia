use std::collections::{HashMap, HashSet};

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_ui::DomTree;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfacePlanarUpload};

use crate::decode::FramePayload;
use crate::instance::{VideoState, VideoSurfaceId};

use super::resolve::FailedSource;

#[derive(Debug, Default)]
pub(crate) struct VideoUiScratch {
    pub(super) seen_surfaces: HashSet<VideoSurfaceId>,
    pub(super) live_surface_keys: HashSet<u32>,
    pub(super) uploaded_revisions: HashMap<u32, u64>,
    pub(super) surface_keys: HashMap<VideoSurfaceId, u32>,
    pub(super) previous_backgrounds: HashMap<VideoSurfaceId, Option<String>>,
    /// Where each surface sat in its document last frame. Purely a lookup for
    /// reaching a node whose surface has gone away: the identity itself no
    /// longer carries a position.
    pub(super) dom_indices: HashMap<VideoSurfaceId, u32>,
    /// Sources that failed to resolve, and when to try them again. Purely a
    /// presenter concern: a surface whose `src` never opened has no session to
    /// hold the backoff for it.
    pub(super) failures: HashMap<VideoSurfaceId, FailedSource>,
    /// Surfaces whose clip was created for that surface alone, so releasing the
    /// last one releases the asset. Presenter bookkeeping: the session holds a
    /// handle and neither knows nor cares who else asked for the same file.
    pub(super) transient: HashSet<VideoSurfaceId>,
    /// What each surface's markup last asked of its transport. Presenter
    /// bookkeeping, because it records what the document said rather than what
    /// the session is doing -- and the difference between the two is the whole
    /// point of keeping it.
    pub(super) authored_transport: HashMap<VideoSurfaceId, super::AuthoredTransport>,
    pipeline_layout: Option<acacia_gpu::api::BindGroupLayout>,
    next_surface_key: u32,
}

impl Resource for VideoUiScratch {}

impl VideoUiScratch {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(super) fn key_for(&mut self, id: &VideoSurfaceId) -> u32 {
        if let Some(&key) = self.surface_keys.get(id) {
            return key;
        }
        loop {
            self.next_surface_key = if self.next_surface_key >= 0x7fff_ffff {
                1
            } else {
                self.next_surface_key + 1
            };
            let key = 0x8000_0000 | self.next_surface_key;
            if !self.surface_keys.values().any(|existing| *existing == key) {
                self.surface_keys.insert(id.clone(), key);
                return key;
            }
        }
    }
}

/// The `background-image` sentinel for a video surface. Any non-empty CSS value
/// makes the painter emit the node's quad; the `video:<key>` form additionally
/// tells the paint pipeline which texture to bind.
pub(super) fn video_sentinel(key: u32) -> String {
    format!("url(\"video:{key}\")")
}

/// Set the node's inline `background-image` to the keyed sentinel (so the
/// painter emits its quad bound to this surface's texture) and mark it dirty so
/// the style cascade picks it up.
pub(super) fn set_background_sentinel(
    dom: &mut DomTree,
    index: usize,
    id: &VideoSurfaceId,
    key: u32,
    previous_backgrounds: &mut HashMap<VideoSurfaceId, Option<String>>,
) {
    let attr_key = "style:background-image".to_string();
    let sentinel = video_sentinel(key);
    let node = &mut dom.nodes[index];
    if node
        .attributes
        .iter()
        .any(|(k, v)| *k == attr_key && *v == sentinel)
    {
        previous_backgrounds.entry(id.clone()).or_insert(None);
        return;
    }
    previous_backgrounds.entry(id.clone()).or_insert_with(|| {
        node.attributes
            .iter()
            .find(|(key, _)| key == "style:background-image")
            .map(|(_, value)| value.clone())
    });
    if let Some(existing) = node.attributes.iter_mut().find(|(k, _)| *k == attr_key) {
        existing.1 = sentinel;
    } else {
        node.attributes.push((attr_key, sentinel));
    }
    dom.mark_dirty(
        index as u32,
        DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

pub(super) fn restore_background(
    dom: &mut DomTree,
    index: usize,
    id: &VideoSurfaceId,
    previous_backgrounds: &mut HashMap<VideoSurfaceId, Option<String>>,
) {
    let Some(previous) = previous_backgrounds.remove(id) else {
        return;
    };
    let node = &mut dom.nodes[index];
    let Some(position) = node.attributes.iter().position(|(key, value)| {
        key == "style:background-image" && value.starts_with("url(\"video:")
    }) else {
        return;
    };
    if let Some(previous) = previous {
        node.attributes[position].1 = previous;
    } else {
        node.attributes.remove(position);
    }
    dom.mark_dirty(
        index as u32,
        DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

/// PreRender: upload changed frames and release textures for removed surfaces.
pub fn video_ui_bind_system(world: &mut World) {
    let state_ptr: *const VideoState = match world.get_resource::<VideoState>() {
        Some(state) => &*state,
        None => return,
    };
    let gpu_ptr: *const GpuDevice = match world.get_resource::<GpuDevice>() {
        Some(gpu) => &*gpu,
        None => return,
    };
    let pipeline_ptr: *const UiPipelineRes = match world.get_resource::<UiPipelineRes>() {
        Some(pipeline) => &*pipeline,
        None => return,
    };
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.live_surface_keys.clear();
    let Some(buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: VideoState, GpuDevice, UiPipelineRes and UiGpuBuffers are
    // distinct resources; only UiGpuBuffers is mutated.
    let state = unsafe { &*state_ptr };
    let gpu = unsafe { &*gpu_ptr };
    let pipeline_res = unsafe { &*pipeline_ptr };
    if scratch.pipeline_layout.as_ref() != Some(&pipeline_res.video_bg_layout) {
        scratch.uploaded_revisions.clear();
        scratch.pipeline_layout = Some(pipeline_res.video_bg_layout.clone());
        buffers.clear_surface_planes();
    }

    for (id, session) in &state.sessions {
        let Some(presented) = session.presented() else {
            continue;
        };
        let (frame, revision) = (presented.frame, presented.revision);
        let Some(&key) = scratch.surface_keys.get(id) else {
            continue;
        };
        scratch.live_surface_keys.insert(key);
        if scratch.uploaded_revisions.get(&key) == Some(&revision)
            && buffers.has_surface_planes(key)
        {
            continue;
        }
        // The planes go up untouched and the shader converts per fragment, so
        // presenting a frame costs three texture writes and no CPU pass over
        // the picture.
        let FramePayload::Yuv420Planar(planes) = &frame.payload;
        if let Err(error) = buffers.upload_surface_planes(
            gpu,
            pipeline_res,
            UiSurfacePlanarUpload {
                key,
                width: frame.width,
                height: frame.height,
                y: &planes.y,
                u: &planes.u,
                v: &planes.v,
                y_stride: planes.y_stride,
                uv_stride: planes.uv_stride,
                yuv_conversion_matrix: frame.yuv_conversion_matrix(),
            },
        ) {
            tracing::warn!(%error, "failed to upload video UI surface");
        } else {
            scratch.uploaded_revisions.insert(key, revision);
        }
    }
    buffers.clear_unused_surfaces(&scratch.live_surface_keys);
    scratch
        .uploaded_revisions
        .retain(|key, _| scratch.live_surface_keys.contains(key));
    scratch.live_surface_keys.clear();
    world.insert_resource(scratch);
}
