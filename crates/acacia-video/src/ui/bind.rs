use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_ui::{DomTree, UiDocumentStore};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiGpuBuffers, UiPipelineRes, UiSurfacePlanarUpload};

use crate::decode::{compose, FramePayload};
use crate::instance::{VideoState, VideoSurfaceId};

use super::resolve::{FailedSource, WatchedSource};

#[derive(Debug, Default)]
pub(crate) struct VideoUiScratch {
    pub(super) seen_surfaces: HashSet<VideoSurfaceId>,
    pub(super) live_surface_keys: HashSet<u32>,
    /// Which surfaces are showing their picture rather than a still. Written by
    /// the presenter, read by the upload below: a surface showing a poster has
    /// no use for three plane textures, and the frame it would upload is not
    /// the one on screen.
    pub(super) showing_picture: HashSet<u32>,
    pub(super) uploaded_revisions: HashMap<u32, u64>,
    /// The sample transform each surface's uniform was last written with.
    /// Kept because a resized box changes the transform while the picture on it
    /// does not, and re-uploading three planes to say so would be the expensive
    /// way to move a letterbox.
    sample_transforms: HashMap<u32, [f32; 6]>,
    /// What each surface's upload did this frame, applied to [`VideoState`]
    /// once the borrows the upload loop holds have ended. Held here rather than
    /// allocated per frame, for the reason `live_surface_keys` is.
    presentation: Vec<(VideoSurfaceId, Result<(), String>)>,
    pub(super) surface_keys: HashMap<VideoSurfaceId, u32>,
    /// What each surface wrote over the background the element already had, so
    /// it can be handed back when the surface stops driving it.
    pub(super) backgrounds: HashMap<VideoSurfaceId, BackgroundMemo>,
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
    /// Successful direct-file sources, shared by surfaces using one handle.
    pub(super) watched_sources: HashMap<AssetId, WatchedSource>,
    /// What each surface's markup last said. Presenter bookkeeping, because it
    /// records what the document asked for rather than what the session is
    /// doing -- and the difference between the two is the whole point of
    /// keeping it.
    pub(super) last_authored: HashMap<VideoSurfaceId, super::AuthoredSurface>,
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

/// The inline attribute this crate drives to say what the element shows.
const BACKGROUND: &str = "style:background-image";

/// What one surface has to show this frame.
///
/// Three states rather than one per cause, because the states are what the
/// author writes a still for: a source that is loading, one that never opened,
/// and one that has not been named yet are all the same nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Showing {
    /// The decoded picture itself.
    Picture,
    /// No picture, and no failure to explain it: loading, not yet sourced,
    /// cleared, or stopped on a surface that asked for its poster back.
    Nothing,
    /// The source failed.
    Failed,
}

/// The `background-image` value a surface in this state should carry, or `None`
/// to hand the element back to whatever its own style said.
///
/// The picture and a still travel by the same route on purpose. A poster is an
/// ordinary image and the painter already draws those, so a placeholder costs
/// one attribute rather than a second paint path -- and an element swapping
/// between the two cannot show both at once, because there is only one value.
pub(super) fn background_value(
    showing: Showing,
    key: u32,
    poster: Option<&str>,
    error_poster: Option<&str>,
) -> Option<String> {
    match showing {
        Showing::Picture => Some(video_sentinel(key)),
        Showing::Nothing => poster.and_then(poster_url),
        Showing::Failed => error_poster.and_then(poster_url),
    }
}

/// The `background-image` sentinel for a video surface. Any non-empty CSS value
/// makes the painter emit the node's quad; the `video:<key>` form additionally
/// tells the paint pipeline which texture to bind.
pub(super) fn video_sentinel(key: u32) -> String {
    format!("url(\"video:{key}\")")
}

/// A poster path as a CSS url, or `None` for a path that cannot be written as
/// one.
///
/// A quote, a backslash, or a newline would end the string early or start an
/// escape, so such a path is refused rather than written and mis-parsed -- the
/// rule the authored fit and position already follow. Nothing is lost by it:
/// these are asset paths, which are slash-separated and carry none of the three.
fn poster_url(path: &str) -> Option<String> {
    if path.is_empty() || path.contains(['"', '\\', '\n', '\r']) {
        return None;
    }
    Some(format!("url(\"{path}\")"))
}

/// What the element's own style said before this crate wrote over it, and what
/// was written, so a background the author has changed since is left alone
/// rather than reverted to a value nobody asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BackgroundMemo {
    author: Option<String>,
    written: String,
}

/// Show `value` on this node, or restore the author's own background when it is
/// `None`.
///
/// One entry point rather than a setter and a restorer, because the presenter
/// makes one decision per surface per frame and this is where it lands. The
/// node is marked dirty only when the value actually changes, so a surface
/// showing the same thing two frames running costs nothing.
pub(super) fn apply_background(
    dom: &mut DomTree,
    index: usize,
    id: &VideoSurfaceId,
    value: Option<String>,
    memos: &mut HashMap<VideoSurfaceId, BackgroundMemo>,
) {
    let current = dom.nodes[index]
        .attributes
        .iter()
        .find(|(key, _)| key == BACKGROUND)
        .map(|(_, value)| value.clone());
    // Whatever the node carries that is not what this crate last wrote is the
    // author's, whether they wrote it before the surface existed or since.
    let ours = memos
        .get(id)
        .is_some_and(|memo| current.as_deref() == Some(memo.written.as_str()));
    let author = match memos.get(id) {
        Some(memo) if ours => memo.author.clone(),
        _ => current.clone(),
    };

    let Some(value) = value else {
        memos.remove(id);
        if !ours {
            return;
        }
        write_background(dom, index, author);
        return;
    };
    memos.insert(
        id.clone(),
        BackgroundMemo {
            author,
            written: value.clone(),
        },
    );
    if current.as_deref() == Some(value.as_str()) {
        return;
    }
    write_background(dom, index, Some(value));
}

fn write_background(dom: &mut DomTree, index: usize, value: Option<String>) {
    let node = &mut dom.nodes[index];
    let position = node
        .attributes
        .iter()
        .position(|(key, _)| key == BACKGROUND);
    match (position, value) {
        (Some(position), Some(value)) => node.attributes[position].1 = value,
        (Some(position), None) => {
            node.attributes.remove(position);
        }
        (None, Some(value)) => node.attributes.push((BACKGROUND.to_string(), value)),
        (None, None) => return,
    }
    dom.mark_dirty(
        index as u32,
        DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

/// The box the layout gave this surface's element, in layout pixels.
///
/// Only the size is read, so this is the node's own box rather than the
/// walked-up absolute rect the hit test needs: the quad the painter emits for
/// the background sentinel is exactly this size, with the picture spanning its
/// whole `uv`.
///
/// `None` while the layout has not run, which is the frame a surface first
/// appears on. The caller falls back to the picture's own size, which is the
/// identity transform -- the surface draws stretched for one frame rather than
/// blank, and is fitted from the next.
fn box_size(
    store: Option<&UiDocumentStore>,
    scratch: &VideoUiScratch,
    id: &VideoSurfaceId,
) -> Option<[f32; 2]> {
    let canvas = store?.get(id.entity())?;
    let index = *scratch.dom_indices.get(id)? as usize;
    let taffy = canvas.dom.nodes.get(index)?.taffy_node?;
    let layout = canvas.layout_tree.layout(taffy);
    Some([layout.width, layout.height])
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
    let store_ptr: Option<*const UiDocumentStore> = match world.get_resource::<UiDocumentStore>() {
        Some(store) => Some(&*store),
        None => None,
    };
    let mut scratch = world
        .remove_resource::<VideoUiScratch>()
        .unwrap_or_default();
    scratch.live_surface_keys.clear();
    scratch.presentation.clear();
    let Some(buffers) = world.get_resource_mut::<UiGpuBuffers>() else {
        world.insert_resource(scratch);
        return;
    };

    // SAFETY: VideoState, GpuDevice, UiPipelineRes, UiDocumentStore and
    // UiGpuBuffers are distinct resources, and only UiGpuBuffers is mutated
    // while these shared references are live. VideoState is mutated below,
    // through a borrow taken from the world after `state` has been read for the
    // last time -- which is why the upload loop records what it did rather than
    // reporting it where it happens.
    let state = unsafe { &*state_ptr };
    let gpu = unsafe { &*gpu_ptr };
    let pipeline_res = unsafe { &*pipeline_ptr };
    let store = store_ptr.map(|store| unsafe { &*store });
    if scratch.pipeline_layout.as_ref() != Some(&pipeline_res.video_bg_layout) {
        scratch.uploaded_revisions.clear();
        scratch.sample_transforms.clear();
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
        // A surface showing a still has no picture on it, so its planes are
        // released rather than refreshed. The frame keeps decoding either way:
        // what is suspended is the upload, not the playback.
        if !scratch.showing_picture.contains(&key) {
            continue;
        }
        scratch.live_surface_keys.insert(key);
        // The fit is computed against the size the picture is *displayed* at,
        // not the size it is coded at: a quarter turn exchanges the axes and a
        // non-square pixel stretches one of them, so a box that letterboxes
        // the coded shape correctly letterboxes the displayed shape wrongly.
        // The two transforms then compose, geometry last, because the fit
        // works in displayed coordinates and the planes are coded ones.
        let coded = [frame.width as f32, frame.height as f32];
        let display = frame.geometry.display_size(coded);
        let fit = state
            .presentation(id)
            .fit_transform(display, box_size(store, &scratch, id).unwrap_or(display));
        let sample_transform = compose(frame.geometry.sample_transform(coded), fit);
        if scratch.uploaded_revisions.get(&key) == Some(&revision)
            && buffers.has_surface_planes(key)
        {
            // The picture has not changed but the box may have. Rewriting the
            // transform alone is what makes a resize cost twenty-four bytes
            // rather than a frame.
            if scratch.sample_transforms.get(&key) != Some(&sample_transform) {
                match buffers.write_surface_transform(gpu, key, sample_transform) {
                    Ok(()) => {
                        scratch.sample_transforms.insert(key, sample_transform);
                        scratch.presentation.push((id.clone(), Ok(())));
                    }
                    Err(error) => scratch.presentation.push((
                        id.clone(),
                        Err(format!("the GPU refused a video surface's fit: {error}")),
                    )),
                }
            }
            continue;
        }
        // The planes go up untouched and the shader converts per fragment, so
        // presenting a frame costs three texture writes and no CPU pass over
        // the picture.
        let FramePayload::Yuv420Planar(planes) = &frame.payload;
        match buffers.upload_surface_planes(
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
                yuv_conversion_matrix: frame.color.yuv_conversion_matrix(),
                gamut_conversion_matrix: frame.color.gamut_conversion_matrix(),
                src_transfer_function: frame.color.src_transfer_function(),
                sample_transform,
            },
        ) {
            Ok(()) => {
                scratch.uploaded_revisions.insert(key, revision);
                scratch.sample_transforms.insert(key, sample_transform);
                scratch.presentation.push((id.clone(), Ok(())));
            }
            Err(error) => scratch.presentation.push((
                id.clone(),
                Err(format!("the GPU refused a video frame: {error}")),
            )),
        }
    }
    buffers.clear_unused_surfaces(&scratch.live_surface_keys);
    scratch
        .uploaded_revisions
        .retain(|key, _| scratch.live_surface_keys.contains(key));
    scratch
        .sample_transforms
        .retain(|key, _| scratch.live_surface_keys.contains(key));
    scratch.live_surface_keys.clear();
    // A failure here is not the session's, so nothing is torn down: the surface
    // records why it is blank and says so once. Reporting it at all is what
    // stops a device refusing every frame from reading, to a game, exactly like
    // a clip that plays perfectly.
    if let Some(state) = world.get_resource_mut::<VideoState>() {
        for (id, outcome) in scratch.presentation.drain(..) {
            state.record_presentation(&id, outcome);
        }
    }
    world.insert_resource(scratch);
}
