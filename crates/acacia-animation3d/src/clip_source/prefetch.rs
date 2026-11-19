use std::any::Any;
use std::collections::{HashMap, HashSet, hash_map};

use acacia_loader::{Handle, HandleState};

use super::streaming::request;
use super::*;
use crate::clip::streaming::ClipSegment;
use crate::clip::{ClipTrackStorage, LoopMode};
use crate::graph::node::{AnimationGraph, GraphNode};
use crate::montage::{Montage, MontageInstance};

/// How far ahead streamed clip segments are requested, and how many may be
/// held only because playback is about to reach them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipStreamingBudget {
    /// Game-time seconds ahead of a moving cursor whose segments are requested.
    pub lookahead_seconds: f32,
    /// Segments held by prefetches and sampled by no animator, across the
    /// fixed and frame evaluation clocks together.
    pub max_prefetch_segments: u32,
}

impl Default for ClipStreamingBudget {
    fn default() -> Self {
        Self {
            lookahead_seconds: 0.25,
            max_prefetch_segments: 256,
        }
    }
}

impl acacia_core::Resource for ClipStreamingBudget {}

/// The streamed clip segments animators hold after the latest evaluation pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClipStreamingStats {
    /// Distinct segments sampled or prefetched.
    pub referenced_segments: u32,
    /// Size of the referenced segments that finished loading.
    pub referenced_bytes: u64,
    /// Referenced segments no animator sampled.
    pub prefetch_segments: u32,
    /// Prefetches the budget refused in the latest pass of each clock.
    pub refused_prefetches: u32,
    /// Referenced segments still loading.
    pub loading_segments: u32,
    /// Clip segments the loader evicted since the resource was created.
    pub evicted_segments: u64,
}

impl acacia_core::Resource for ClipStreamingStats {}

/// One evaluation clock's prefetches: the start segments it holds for each
/// graph and montage its latest pass evaluated, and what that pass admitted.
#[derive(Default)]
pub(crate) struct ClipPrefetch {
    pass: u64,
    lookahead: f32,
    admission: Admission,
    /// Keyed by the address of the graph or montage, which the set holds.
    entries: HashMap<usize, EntrySet>,
    /// Keys of `entries` in the order this pass first used them.
    order: Vec<usize>,
    census: HashMap<AssetId, bool>,
}

#[derive(Default)]
struct Admission {
    capacity: u32,
    admitted: u32,
    refused: u32,
    /// Segments sampled or admitted so far this pass. Another reference to one
    /// costs nothing.
    referenced: HashSet<AssetId>,
}

impl Admission {
    fn admit(&mut self, id: AssetId) -> bool {
        if self.referenced.contains(&id) {
            return true;
        }
        if self.admitted < self.capacity {
            self.admitted += 1;
            self.referenced.insert(id);
            return true;
        }
        self.refused += 1;
        false
    }
}

struct EntrySet {
    /// Keeps the key's address from being reused by another asset.
    _owner: Arc<dyn Any + Send + Sync>,
    /// Each clip the owner plays and the clip time its playback starts at.
    starts: Vec<(AssetId, f32)>,
    held: Vec<Handle<ClipSegment>>,
    used: bool,
}

impl ClipPrefetch {
    /// Start pass `pass`, sharing the budget with the other clock's latest pass.
    pub(crate) fn begin(&mut self, pass: u64, budget: &ClipStreamingBudget, other_admitted: u32) {
        let lookahead = budget.lookahead_seconds;
        self.pass = pass;
        self.lookahead = if lookahead.is_finite() && lookahead > 0.0 {
            lookahead
        } else {
            0.0
        };
        self.admission.capacity = budget.max_prefetch_segments.saturating_sub(other_admitted);
        self.admission.admitted = 0;
        self.admission.refused = 0;
        self.admission.referenced.clear();
        self.order.clear();
        for set in self.entries.values_mut() {
            set.used = false;
        }
    }

    pub(crate) fn pass(&self) -> u64 {
        self.pass
    }

    pub(crate) fn lookahead(&self) -> f32 {
        self.lookahead
    }

    /// Prefetch-only segments the latest pass admitted.
    pub(crate) fn admitted(&self) -> u32 {
        self.admission.admitted
    }

    /// Queue the start segments of `graph` and of the active `montages`.
    pub(crate) fn enter(
        &mut self,
        graph: &Arc<AnimationGraph>,
        montages: &HashMap<String, MontageInstance>,
        server: &AssetServer,
    ) {
        self.use_set(key(graph), || {
            EntrySet::new(graph.clone(), graph_starts(graph))
        });
        let mut active: Vec<_> = montages.iter().collect();
        active.sort_unstable_by(|left, right| left.0.cmp(right.0));
        for (_, instance) in active {
            let Some(montage) = server
                .get_handle::<Montage>(instance.montage_id)
                .and_then(|handle| handle.get())
            else {
                continue;
            };
            self.use_set(key(&montage), || {
                let starts = montage
                    .sections
                    .iter()
                    .map(|section| (section.clip.clip_id, section.clip_start))
                    .collect();
                EntrySet::new(montage.clone(), starts)
            });
        }
    }

    fn use_set(&mut self, key: usize, create: impl FnOnce() -> EntrySet) {
        let set = self.entries.entry(key).or_insert_with(create);
        if !set.used {
            set.used = true;
            self.order.push(key);
        }
    }

    /// Admit one cache's travel after counting what it sampled.
    pub(super) fn travel(&mut self, streams: &mut ClipStreamCache, server: &AssetServer) {
        streams.set_prefetch_pass(self.pass);
        self.admission.referenced.extend(streams.sampled());
        let admission = &mut self.admission;
        streams.hold_travel(server, |id| admission.admit(id));
    }

    /// Keep what the latest evaluation of an animator the evaluation cadence
    /// skips held, as if it evaluated again: its start sets, its samples and,
    /// within this pass's budget, its travel.
    pub(crate) fn keep(
        &mut self,
        graph: &Arc<AnimationGraph>,
        montages: &HashMap<String, MontageInstance>,
        streams: &mut ClipStreamCache,
        server: &AssetServer,
    ) {
        self.enter(graph, montages, server);
        self.travel(streams, server);
    }

    /// Admit the queued start segments after every travel of the pass, and
    /// drop the sets of graphs and montages the pass did not evaluate.
    pub(crate) fn finish(&mut self, server: &AssetServer) {
        let Self {
            admission,
            entries,
            order,
            ..
        } = self;
        for key in order.iter() {
            let Some(set) = entries.get_mut(key) else {
                continue;
            };
            let previous = std::mem::take(&mut set.held);
            for &(clip, start) in &set.starts {
                let Some(id) = start_segment(server, clip, start) else {
                    continue;
                };
                if set.held.iter().any(|handle| handle.id() == id) || !admission.admit(id) {
                    continue;
                }
                let handle = previous
                    .iter()
                    .find(|handle| handle.id() == id)
                    .cloned()
                    .or_else(|| request(server, id));
                set.held.extend(handle);
            }
        }
        entries.retain(|_, set| set.used);
    }

    /// Count the segments `caches` and both clocks' start sets hold, each once.
    pub(crate) fn census<'a>(
        &mut self,
        other: &ClipPrefetch,
        caches: impl Iterator<Item = &'a ClipStreamCache>,
    ) -> ClipStreamingStats {
        let mut stats = ClipStreamingStats {
            refused_prefetches: self
                .admission
                .refused
                .saturating_add(other.admission.refused),
            ..ClipStreamingStats::default()
        };
        let mut seen = std::mem::take(&mut self.census);
        seen.clear();
        let starts = self
            .entries
            .values()
            .chain(other.entries.values())
            .flat_map(|set| set.held.iter().map(|handle| (handle, false)));
        for (handle, sampled) in caches.flat_map(|cache| cache.holdings()).chain(starts) {
            match seen.entry(handle.id()) {
                hash_map::Entry::Occupied(mut entry) => *entry.get_mut() |= sampled,
                hash_map::Entry::Vacant(entry) => {
                    entry.insert(sampled);
                    stats.referenced_segments += 1;
                    stats.referenced_bytes += handle.get().map_or(0, |segment| segment.byte_count);
                    stats.loading_segments += u32::from(handle.state() == HandleState::Loading);
                }
            }
        }
        stats.prefetch_segments = seen.values().filter(|sampled| !**sampled).count() as u32;
        self.census = seen;
        stats
    }
}

fn key<T>(owner: &Arc<T>) -> usize {
    Arc::as_ptr(owner).addr()
}

impl EntrySet {
    fn new(owner: Arc<dyn Any + Send + Sync>, starts: Vec<(AssetId, f32)>) -> Self {
        Self {
            _owner: owner,
            starts,
            held: Vec::new(),
            used: false,
        }
    }
}

/// The clips of the graph's clip samplers and blend spaces, each entered at 0.
fn graph_starts(graph: &AnimationGraph) -> Vec<(AssetId, f32)> {
    let mut starts = Vec::new();
    for node in &graph.nodes {
        match node {
            GraphNode::SampleClip { clip, .. } => starts.push((clip.clip_id, 0.0)),
            GraphNode::BlendSpace1D { entries, .. } => {
                starts.extend(entries.iter().map(|entry| (entry.clip.clip_id, 0.0)));
            }
            GraphNode::BlendSpace2D { entries, .. } => {
                starts.extend(entries.iter().map(|entry| (entry.clip.clip_id, 0.0)));
            }
            _ => {}
        }
    }
    starts
}

/// The segment a streamed clip's playback from `start` begins in. Only an
/// already loaded clip header is read; nothing is loaded for it.
fn start_segment(server: &AssetServer, clip: AssetId, start: f32) -> Option<AssetId> {
    let clip = server.get_handle::<AnimationClip3D>(clip)?.get()?;
    match &clip.tracks {
        ClipTrackStorage::Segmented(index) => {
            index.at(clip.wrap_time(start)).map(|segment| segment.id)
        }
        ClipTrackStorage::Resident(_) => None,
    }
}

impl AnimationClip3D {
    /// Append the segments a cursor at `cursor` enters when it moves on by
    /// `distance`, nearest first, leaving out the segment it is in.
    pub(super) fn travel_segments(
        &self,
        cursor: f32,
        forward: bool,
        distance: f32,
        out: &mut Vec<AssetId>,
    ) {
        let ClipTrackStorage::Segmented(index) = &self.tracks else {
            return;
        };
        let segments = index.segments();
        let last = segments.len().saturating_sub(1);
        if last == 0 {
            return;
        }
        let mut position = self.wrap_time(cursor);
        let mut current = segments
            .partition_point(|segment| segment.end <= position)
            .min(last);
        let first = current;
        let mut remaining = distance;
        // Whether clip time grows as the cursor moves.
        let mut ahead = forward;
        match self.loop_mode {
            // A cursor past either end covers that overshoot before clip time moves.
            LoopMode::Once => remaining -= (cursor - position).abs(),
            LoopMode::Loop => {}
            LoopMode::PingPong => {
                ahead = forward == (cursor.rem_euclid(2.0 * self.duration) < self.duration);
            }
        }
        let listed = out.len();
        for _ in 0..2 * segments.len() {
            let segment = &segments[current];
            let exit = if ahead {
                segment.end - position
            } else {
                position - segment.start
            };
            if exit > remaining {
                break;
            }
            remaining -= exit;
            match (ahead, self.loop_mode) {
                (true, _) if current < last => {
                    current += 1;
                    position = segments[current].start;
                }
                (false, _) if current > 0 => {
                    current -= 1;
                    position = segments[current].end;
                }
                (_, LoopMode::Once) => break,
                (true, LoopMode::Loop) => {
                    current = 0;
                    position = segments[0].start;
                }
                (false, LoopMode::Loop) => {
                    current = last;
                    position = segments[last].end;
                }
                (true, LoopMode::PingPong) => {
                    ahead = false;
                    position = segment.end;
                }
                (false, LoopMode::PingPong) => {
                    ahead = true;
                    position = segment.start;
                }
            }
            let id = segments[current].id;
            if current != first && !out[listed..].contains(&id) {
                out.push(id);
                if out.len() - listed == last {
                    break;
                }
            }
        }
    }
}
