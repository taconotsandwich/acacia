use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_ui_mount::UIExtensionElement;
use acacia_ui_paint::{UIDynamicSourceFormat, UIDynamicSourceId};

use super::resolve::{FailedSource, WatchedSource};
use crate::instance::{VideoState, VideoSurfaceId};

#[derive(Default)]
pub(crate) struct VideoUIScratch {
    pub(super) seen_surfaces: HashSet<VideoSurfaceId>,
    pub(super) showing_picture: HashMap<VideoSurfaceId, UIDynamicSourceId>,
    pub(super) attached_formats: HashMap<VideoSurfaceId, UIDynamicSourceFormat>,
    pub(super) elements: HashMap<VideoSurfaceId, UIExtensionElement>,
    pub(super) surface_keys: HashMap<VideoSurfaceId, u32>,
    pub(super) failures: HashMap<VideoSurfaceId, FailedSource>,
    pub(super) transient: HashSet<VideoSurfaceId>,
    pub(super) watched_sources: HashMap<AssetId, WatchedSource>,
    pub(super) last_authored: HashMap<VideoSurfaceId, super::AuthoredSurface>,
    pub(super) uploads: Mutex<Uploads>,
    next_voice_key: u32,
}

impl Resource for VideoUIScratch {}

#[derive(Default)]
pub(super) struct Uploads {
    pub(super) frames: HashMap<VideoSurfaceId, UploadedFrame>,
    pub(super) outcomes: Vec<(VideoSurfaceId, u32, Result<(), crate::error::VideoPresentationError>)>,
    pub(super) next_revision: u64,
}

pub(super) struct UploadedFrame {
    pub(super) generation: u32,
    pub(super) source_revision: u64,
    pub(super) transform: [f32; 6],
    pub(super) revision: u64,
}

impl VideoUIScratch {
    pub(super) fn key_for(&mut self, id: &VideoSurfaceId) -> u32 {
        if let Some(&key) = self.surface_keys.get(id) {
            return key;
        }
        loop {
            self.next_voice_key = if self.next_voice_key >= 0x7fff_ffff {
                1
            } else {
                self.next_voice_key + 1
            };
            let key = 0x8000_0000 | self.next_voice_key;
            if !self.surface_keys.values().any(|existing| *existing == key) {
                self.surface_keys.insert(id.clone(), key);
                return key;
            }
        }
    }

    pub(super) fn invalidate(&mut self, id: &VideoSurfaceId) {
        self.uploads
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .frames
            .remove(id);
    }

    pub(super) fn apply_presentation(&mut self, state: &mut VideoState) {
        let uploads = self
            .uploads
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (id, generation, outcome) in uploads.outcomes.drain(..) {
            if state
                .snapshot(id.token())
                .is_some_and(|snapshot| snapshot.generation == generation)
            {
                state.record_presentation(&id, outcome);
            }
        }
    }
}
