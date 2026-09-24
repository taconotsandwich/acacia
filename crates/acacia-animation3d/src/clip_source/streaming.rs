use std::collections::{HashMap, hash_map};

use acacia_loader::{Handle, HandleState};

use super::*;
use crate::clip::streaming::{ClipSegment, ClipSegmentRef};

/// Consumer-owned load interest. Dropping/cancelling this cache releases its
/// requests and eviction pins, not another consumer's shared asset load.
#[derive(Default)]
pub struct ClipStreamCache {
    entries: HashMap<AssetId, Entry>,
    /// Segments the latest evaluation's samples move into next, nearest first
    /// per sampler.
    pub(super) travel: Vec<AssetId>,
    /// The evaluation pass that last admitted this cache's prefetches.
    prefetch_pass: u64,
}

struct Entry {
    handle: Handle<ClipSegment>,
    sample: Option<Result<Arc<ClipSegment>, ClipSampleError>>,
    used: bool,
    /// Resolved for a sample this frame rather than only held for a prefetch.
    sampled: bool,
}

impl ClipStreamCache {
    pub fn cancel(&mut self) {
        self.entries.clear();
        self.travel.clear();
    }

    pub fn begin_frame(&mut self) {
        for entry in self.entries.values_mut() {
            entry.used = false;
            entry.sampled = false;
            entry.sample = None;
        }
        self.travel.clear();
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
            hash_map::Entry::Vacant(slot) => slot.insert(Entry {
                handle: request(server, id).ok_or(ClipSampleError::Missing { asset: id })?,
                sample: None,
                used: true,
                sampled: true,
            }),
        };
        entry.used = true;
        entry.sampled = true;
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

    /// Keep `id` requested through this frame without sampling it. A segment
    /// neither loaded nor in a catalog is skipped.
    pub(super) fn hold(&mut self, server: &AssetServer, id: AssetId) {
        match self.entries.entry(id) {
            hash_map::Entry::Occupied(entry) => entry.into_mut().used = true,
            hash_map::Entry::Vacant(slot) => {
                if let Some(handle) = request(server, id) {
                    slot.insert(Entry {
                        handle,
                        sample: None,
                        used: true,
                        sampled: false,
                    });
                }
            }
        }
    }

    /// Hold the travel segments `admit` accepts, nearest first, and release
    /// the refused ones no sampler of this cache reads.
    pub(super) fn hold_travel(
        &mut self,
        server: &AssetServer,
        mut admit: impl FnMut(AssetId) -> bool,
    ) {
        let travel = std::mem::take(&mut self.travel);
        for &id in &travel {
            if admit(id) {
                self.hold(server, id);
            } else if self.entries.get(&id).is_some_and(|entry| !entry.sampled) {
                self.entries.remove(&id);
            }
        }
        self.travel = travel;
    }

    pub(super) fn sampled(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.sampled)
            .map(|(id, _)| *id)
    }

    pub(super) fn set_prefetch_pass(&mut self, pass: u64) {
        self.prefetch_pass = pass;
    }

    /// Drop the segments held only for a prefetch unless the pass that
    /// admitted them is one of `live`.
    pub(crate) fn release_prefetch(&mut self, live: [u64; 2]) {
        if !live.contains(&self.prefetch_pass) {
            self.entries.retain(|_, entry| entry.sampled);
        }
    }

    /// Each held segment, and whether this cache's latest frame sampled it.
    pub(super) fn holdings(&self) -> impl Iterator<Item = (&Handle<ClipSegment>, bool)> {
        self.entries
            .values()
            .map(|entry| (&entry.handle, entry.sampled))
    }
}

/// The shared handle of segment `id`, starting its load when a catalog has it.
pub(super) fn request(server: &AssetServer, id: AssetId) -> Option<Handle<ClipSegment>> {
    server.get_handle::<ClipSegment>(id).or_else(|| {
        server
            .has_catalog_entry(id)
            .then(|| server.load::<ClipSegment>(id))
    })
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
