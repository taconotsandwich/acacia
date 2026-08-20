use std::collections::{HashMap, HashSet};

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_ui::DomTree;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfaceRgbaUpload};

use crate::instance::{SurfaceId, VideoState};

use super::UiVideoStreams;

#[derive(Debug, Default)]
pub(crate) struct VideoUiScratch {
    pub(super) seen_surfaces: HashSet<SurfaceId>,
    pub(super) live_surface_keys: HashSet<u32>,
    pub(super) uploaded_revisions: HashMap<u32, u64>,
    pub(super) surface_keys: HashMap<SurfaceId, u32>,
    pub(super) previous_backgrounds: HashMap<SurfaceId, Option<String>>,
    pipeline_layout: Option<acacia_gpu::api::BindGroupLayout>,
    next_surface_key: u32,
}

impl Resource for VideoUiScratch {}

impl VideoUiScratch {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(super) fn key_for(&mut self, id: SurfaceId) -> u32 {
        if let Some(&key) = self.surface_keys.get(&id) {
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
                self.surface_keys.insert(id, key);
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
    id: SurfaceId,
    key: u32,
    previous_backgrounds: &mut HashMap<SurfaceId, Option<String>>,
) {
    let attr_key = "style:background-image".to_string();
    let sentinel = video_sentinel(key);
    let node = &mut dom.nodes[index];
    if node
        .attributes
        .iter()
        .any(|(k, v)| *k == attr_key && *v == sentinel)
    {
        previous_backgrounds.entry(id).or_insert(None);
        return;
    }
    previous_backgrounds.entry(id).or_insert_with(|| {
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
    id: SurfaceId,
    previous_backgrounds: &mut HashMap<SurfaceId, Option<String>>,
) {
    let Some(previous) = previous_backgrounds.remove(&id) else {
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
    let streams_ptr: *const UiVideoStreams = match world.get_resource::<UiVideoStreams>() {
        Some(streams) => &*streams,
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

    // SAFETY: VideoState, UiVideoStreams, GpuDevice, UiPipelineRes and
    // UiGpuBuffers are distinct resources; only UiGpuBuffers is mutated.
    let state = unsafe { &*state_ptr };
    let streams = unsafe { &*streams_ptr };
    let gpu = unsafe { &*gpu_ptr };
    let pipeline_res = unsafe { &*pipeline_ptr };
    if scratch.pipeline_layout.as_ref() != Some(&pipeline_res.text_bg_layout) {
        scratch.uploaded_revisions.clear();
        scratch.pipeline_layout = Some(pipeline_res.text_bg_layout.clone());
        buffers.clear_surface_rgba();
    }

    for (&id, pb) in &state.playbacks {
        if pb.clip.get().is_none() {
            continue;
        }
        let Some((frame, revision)) = streams.current_with_revision(id) else {
            continue;
        };
        let Some(&key) = scratch.surface_keys.get(&id) else {
            continue;
        };
        scratch.live_surface_keys.insert(key);
        if scratch.uploaded_revisions.get(&key) == Some(&revision) && buffers.has_surface_rgba(key)
        {
            continue;
        }
        if let Err(error) = buffers.upload_surface_rgba(
            gpu,
            pipeline_res,
            UiSurfaceRgbaUpload {
                key,
                width: frame.width,
                height: frame.height,
                rgba: &frame.rgba,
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
