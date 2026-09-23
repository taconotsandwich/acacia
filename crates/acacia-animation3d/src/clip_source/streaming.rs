use std::collections::{HashMap, hash_map};

use acacia_loader::{Handle, HandleState};

use super::*;
use crate::clip::streaming::{ClipSegment, ClipSegmentRef};

/// Consumer-owned load interest. Dropping/cancelling this cache releases its
/// requests and eviction pins, not another consumer's shared asset load.
#[derive(Default)]
pub struct ClipStreamCache {
    entries: HashMap<AssetId, Entry>,
}

struct Entry {
    handle: Handle<ClipSegment>,
    sample: Option<Result<Arc<ClipSegment>, ClipSampleError>>,
    used: bool,
}

impl ClipStreamCache {
    pub fn cancel(&mut self) {
        self.entries.clear();
    }

    pub fn begin_frame(&mut self) {
        for entry in self.entries.values_mut() {
            entry.used = false;
            entry.sample = None;
        }
    }

    pub fn finish_frame(&mut self) {
        self.entries.retain(|_, entry| entry.used);
    }

    pub fn active_requests(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn resolve(
        &mut self,
        server: &AssetServer,
        reference: &ClipSegmentRef,
    ) -> Result<Arc<ClipSegment>, ClipSampleError> {
        let id = reference.id;
        let entry = match self.entries.entry(id) {
            hash_map::Entry::Occupied(entry) => entry.into_mut(),
            hash_map::Entry::Vacant(slot) => {
                let handle = server
                    .get_handle::<ClipSegment>(id)
                    .or_else(|| {
                        server
                            .has_catalog_entry(id)
                            .then(|| server.load::<ClipSegment>(id))
                    })
                    .ok_or(ClipSampleError::Missing { asset: id })?;
                slot.insert(Entry {
                    handle,
                    sample: None,
                    used: true,
                })
            }
        };
        entry.used = true;
        // Freeze availability and the asset revision for this evaluation. A
        // completion/reload between pose and morph sampling takes effect next frame.
        let result = entry
            .sample
            .get_or_insert_with(|| {
                if let Some(error) = entry.handle.error() {
                    Err(ClipSampleError::LoadFailed {
                        asset: id,
                        reason: error.to_string(),
                    })
                } else if let Some(segment) = entry.handle.get() {
                    Ok(segment)
                } else if entry.handle.state() == HandleState::Missing {
                    Err(ClipSampleError::Missing { asset: id })
                } else {
                    Err(ClipSampleError::Unavailable { asset: id })
                }
            })
            .clone()?;
        if !result.matches(reference) {
            return Err(ClipSampleError::LoadFailed {
                asset: id,
                reason: "clip segment content does not match its owning clip".into(),
            });
        }
        Ok(result)
    }
}

pub(crate) enum SampleTracks<'a> {
    Resident(&'a crate::clip::ClipTracks),
    Segment(Arc<ClipSegment>),
}

impl SampleTracks<'_> {
    pub(crate) fn tracks(&self) -> &crate::clip::ClipTracks {
        match self {
            Self::Resident(tracks) => tracks,
            Self::Segment(segment) => &segment.tracks,
        }
    }
}

impl crate::clip::AnimationClip3D {
    pub(crate) fn resolve_tracks<'a>(
        &'a self,
        server: Option<&AssetServer>,
        time: f32,
        cache: &mut ClipStreamCache,
    ) -> Result<SampleTracks<'a>, ClipSampleError> {
        use crate::clip::ClipTrackStorage;
        match &self.tracks {
            ClipTrackStorage::Resident(tracks) => Ok(SampleTracks::Resident(tracks)),
            ClipTrackStorage::Segmented(index) => {
                let reference = index.at(self.wrap_time(time)).ok_or_else(|| {
                    crate::clip::ClipStreamError::Invalid(
                        "sample time is outside the segment table".into(),
                    )
                })?;
                let server = server.ok_or(ClipSampleError::Unavailable {
                    asset: reference.id,
                })?;
                let segment = cache.resolve(server, reference)?;
                if segment.tracks.bones.len() + segment.tracks.morphs.len()
                    != index.track_count as usize
                {
                    return Err(crate::clip::ClipStreamError::Invalid(
                        "segment track count differs from clip metadata".into(),
                    )
                    .into());
                }
                Ok(SampleTracks::Segment(segment))
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/clip_source_streaming.rs"]
mod tests;
