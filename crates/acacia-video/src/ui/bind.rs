use std::collections::{HashMap, HashSet};

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_ui::{MountedUiInstance, UiPropertyId};
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfaceRgbaUpload};

use crate::instance::{SurfaceId, VideoState};

use super::UiVideoStreams;

#[derive(Debug, Default)]
pub(crate) struct VideoUiScratch {
    pub(super) seen_surfaces: HashSet<SurfaceId>,
    pub(super) live_surface_keys: HashSet<u32>,
    pub(super) uploaded_revisions: HashMap<u32, u64>,
    pub(super) surface_keys: HashMap<SurfaceId, u32>,
    /// Surfaces this adapter wrote a sentinel override onto, so it only ever
    /// clears one it installed itself.
    pub(super) sentinel_surfaces: HashSet<SurfaceId>,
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

/// The longhand a video surface's sentinel is written to.
fn background_image() -> UiPropertyId {
    acacia_ui::longhand_id("background-image").expect("`background-image` is a canonical longhand")
}

/// Write the keyed sentinel as this node's runtime `background-image`, so the
/// painter emits its quad bound to this surface's texture.
///
/// The override is the mounted instance's, not the document's: a second canvas
/// mounting the same markup keeps whatever its own surface wrote. Writing the
/// same sentinel again changes nothing and costs nothing, so the reconcile pass
/// can call this every frame and a remounted document heals itself.
pub(super) fn set_background_sentinel(
    canvas: &mut MountedUiInstance,
    index: u32,
    id: SurfaceId,
    key: u32,
    sentinel_surfaces: &mut HashSet<SurfaceId>,
) {
    if canvas
        .write_style_at(index, background_image(), &video_sentinel(key))
        .is_ok()
    {
        sentinel_surfaces.insert(id);
    }
}

/// Clear the sentinel this adapter installed, handing `background-image` back
/// to whatever the cascade says without this override.
pub(super) fn restore_background(
    canvas: &mut MountedUiInstance,
    index: u32,
    id: SurfaceId,
    sentinel_surfaces: &mut HashSet<SurfaceId>,
) {
    if !sentinel_surfaces.remove(&id) {
        return;
    }
    let _ = canvas.write_style_at(index, background_image(), "");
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
