use std::sync::Arc;

use acacia_ecs::world::World;
use smallvec::SmallVec;

use crate::{
    bindings::ResolvedCallback,
    error::TweenError,
    handle::{PlaybackLease, TweenPlaybackState, TweenSnapshot},
    id::TweenId,
    lifecycle::TweenOutcome,
    settings::{TweenCycleMode, TweenSettings},
    time::{cycle_leg, sample_cycles},
    value::TweenValue,
};

use super::{
    capture::{CaptureEvent, GroupOffset},
    target::ResolvedTarget,
};

mod instantiate;
pub(super) use instantiate::{new_node, resolve_leaf};

// Inline storage lets the bounded node pool reuse restoration targets without
// allocating one box per leaf on each replay.
#[allow(clippy::large_enum_variant)]
pub(super) enum NodeContent {
    Leaf {
        target: ResolvedTarget,
        /// Set only when restoring writes somewhere other than `target`.
        restore_target: Option<Box<ResolvedTarget>>,
        baseline: TweenValue,
        from: Option<TweenValue>,
        to: TweenValue,
        effect: Option<crate::effects::Effect>,
    },
    Callback(ResolvedCallback),
    Delay,
    Sequence,
}

pub(super) struct Node {
    pub parent: Option<usize>,
    pub activated: bool,
    pub owned: bool,
    pub write_enabled: bool,
    pub end_candidate: bool,
    pub at: f64,
    pub settings: TweenSettings,
    pub duration: f64,
    pub first_start: f64,
    pub content: NodeContent,
    pub has_callbacks: bool,
    pub subtree_end: usize,
    pub offsets: Vec<GroupOffset>,
    pub warp: Option<Arc<super::warp::TimeWarp>>,
    pub(super) owned_entries: super::ownership_index::OwnedEntries,
}

impl Node {
    /// Where restoring this leaf writes. Only leaves have baselines to restore.
    pub(super) fn restoration(&self) -> &ResolvedTarget {
        let NodeContent::Leaf {
            target,
            restore_target,
            ..
        } = &self.content
        else {
            unreachable!("only leaves are restored");
        };
        restore_target.as_deref().unwrap_or(target)
    }
}

/// A node's direct children. Nodes sit depth first, so its first child follows it
/// and each later child follows the subtree of the one before.
pub(super) fn child_nodes(nodes: &[Node], parent: usize) -> impl Iterator<Item = usize> + '_ {
    let end = nodes[parent].subtree_end;
    std::iter::successors(
        Some(parent + 1).filter(|&first| first < end),
        move |&child| Some(nodes[child].subtree_end).filter(|&next| next < end),
    )
}

pub(super) fn output_count(nodes: &[Node]) -> usize {
    nodes.iter().filter(|node| matches!(&node.content, NodeContent::Leaf { target, .. } if target.output().is_some())).count()
}

pub(super) fn prepare_targets(nodes: &mut [Node], world: &mut World) -> Result<(), TweenError> {
    for node in nodes {
        if let NodeContent::Leaf {
            target,
            restore_target,
            ..
        } = &mut node.content
        {
            target.prepare(world)?;
            if let Some(restore_target) = restore_target {
                restore_target.prepare(world)?;
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct NodeTime {
    pub content: f64,
    pub fraction: f32,
    pub mirror_ease: bool,
    pub cycle: u64,
}

pub(super) struct Playback {
    pub id: TweenId,
    /// Present once something observes this playback. Unobserved playbacks keep
    /// their state here and allocate nothing to report it.
    pub lease: Option<Arc<PlaybackLease>>,
    /// Boxed because most roots have none. Moves to the lease if one appears.
    pub(super) retirement: Option<Box<crate::handle::LeaselessRetirement>>,
    pub marker_reservations: Option<crate::capacity::CallbackReservation>,
    pub(super) completion_backup: SmallVec<[(u64, f64, f64); 1]>,
    pub nodes: SmallVec<[Node; 1]>,
    pub activation_order: SmallVec<[usize; 1]>,
    pub(super) times: SmallVec<[Option<NodeTime>; 1]>,
    pub(super) capture_order: SmallVec<[CaptureEvent; 1]>,
    pub(super) capture_cursor: usize,
    pub(super) ordered_writes: Vec<(usize, TweenValue, u32, usize)>,
    pub elapsed: f64,
    pub last_step: u64,
    pub write_failed: bool,
    pub started: bool,
    pub callback_position: f64,
    pub callbacks_started: bool,
    pub paused: bool,
    pub time_scale: f64,
    pub sequence: u64,
    pub has_world_targets: bool,
    pub has_warps: bool,
    pub(super) guarded_by_structure: bool,
    value_sensitive: bool,
    /// Leaves writing a named field, counted so the runtime knows when a step may
    /// have changed part of a sensitive value.
    pub(super) field_writers: usize,
    checked_at_epoch: Option<u64>,
    checked_at_field_epoch: u64,
    /// Root facts every pass over the live roots asks for. Keeping them here
    /// lets those passes stay in the arena instead of visiting each root's nodes.
    pub(super) clock: crate::TweenClock,
    pub(super) phase: crate::TweenUpdatePhase,
    pub(super) has_callbacks: bool,
    root_duration: f64,
    /// Physical words this root may write, as counted by the ownership index.
    pub(super) ownership_keys: usize,
    /// Leaves still to claim their targets. Once zero, a step has nothing to activate.
    pub(super) pending_activations: usize,
    /// Whether any node has released ownership and may still need its final write.
    pub(super) has_end_candidates: bool,
}

impl Playback {
    pub(super) fn write_capacity(&self) -> usize {
        self.nodes.len()
            + self
                .nodes
                .iter()
                .map(|node| node.offsets.len())
                .sum::<usize>()
    }

    pub(super) fn new_outputs(&self, queue: &crate::output::OutputQueue) -> usize {
        self.nodes
            .iter()
            .filter(|node| match &node.content {
                NodeContent::Leaf { target, .. } => target
                    .output()
                    .is_some_and(|output| !queue.contains(&output.state)),
                _ => false,
            })
            .count()
    }
    pub(super) fn release_output_slots(&self, queue: &mut crate::output::OutputQueue) {
        for node in &self.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                if let Some(output) = target.output() {
                    queue.release(output.state.id);
                }
            }
        }
    }
    pub(super) fn output_count(&self) -> usize {
        output_count(&self.nodes)
    }
    pub(super) fn set_output_owners(&mut self) {
        for node in &mut self.nodes {
            if let NodeContent::Leaf {
                target,
                restore_target,
                ..
            } = &mut node.content
            {
                target.set_output_owner(self.id);
                if let Some(restore_target) = restore_target {
                    restore_target.set_output_owner(self.id);
                }
            }
        }
    }

    pub(super) fn prepare_targets(&mut self, world: &mut World) -> Result<(), TweenError> {
        prepare_targets(&mut self.nodes, world)
    }

    pub fn validate_targets(&self, world: &World) -> Result<(), TweenOutcome> {
        for node in &self.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                target.validate(world)?;
            }
        }
        Ok(())
    }

    /// `validate_targets` for a caller holding the world exclusively, which spares
    /// plain local transforms the component lock.
    pub(super) fn check_targets(&self, world: &mut World) -> Result<(), TweenOutcome> {
        for node in &self.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                target.validate_exclusive(world)?;
            }
        }
        Ok(())
    }

    /// Records a check its caller just made, so the next step need not repeat it.
    pub(super) fn mark_checked(&mut self, epoch: u64, field_epoch: u64) {
        self.checked_at_epoch = Some(epoch);
        self.checked_at_field_epoch = field_epoch;
    }

    /// The check each root gets every step and on every maintenance pass. Targets
    /// only a structural change can invalidate skip it until one happens. A bad
    /// value written directly to such a target goes unnoticed: a running playback
    /// overwrites it, and a paused one leaves it in place. Rotations and colors
    /// also recheck after any tween writes a named field, since writing part of a
    /// value can break them without being a bad value itself.
    #[inline(always)]
    pub(super) fn validate_at_epoch(
        &mut self,
        world: &mut World,
        epoch: u64,
        field_epoch: u64,
    ) -> Result<(), TweenOutcome> {
        if self.guarded_by_structure
            && self.checked_at_epoch == Some(epoch)
            && (!self.value_sensitive || self.checked_at_field_epoch == field_epoch)
        {
            return Ok(());
        }
        self.validate_now(world, epoch, field_epoch)
    }

    fn validate_now(
        &mut self,
        world: &mut World,
        epoch: u64,
        field_epoch: u64,
    ) -> Result<(), TweenOutcome> {
        measure_count!(target_checks);
        self.check_targets(world)?;
        self.mark_checked(epoch, field_epoch);
        Ok(())
    }

    /// End this root's ownership, leaving each owned node as a final write candidate.
    pub(super) fn end_ownership(&mut self) {
        for node in &mut self.nodes {
            node.end_candidate |= node.owned;
            node.owned = false;
        }
        self.has_end_candidates = true;
    }

    pub fn conflicts(&self, other: &Self) -> bool {
        self.nodes.iter().any(|node| {
            let NodeContent::Leaf { target, .. } = &node.content else {
                return false;
            };
            other.writes_over(target)
        })
    }

    pub fn writes_over(&self, target: &ResolvedTarget) -> bool {
        self.nodes.iter().any(|node| {
            matches!(&node.content,
            NodeContent::Leaf { target: other, .. } if target.overlaps(other))
        })
    }

    #[inline]
    pub(super) fn next_capture_time(&self) -> Option<f64> {
        let capture = self
            .capture_order
            .get(self.capture_cursor)
            .map(|event| event.at);
        let activation = (self.pending_activations != 0)
            .then(|| {
                self.nodes
                    .iter()
                    .filter(|node| {
                        !node.activated && matches!(node.content, NodeContent::Leaf { .. })
                    })
                    .map(|node| node.first_start)
                    .min_by(f64::total_cmp)
            })
            .flatten();
        capture
            .into_iter()
            .chain(activation)
            .filter(|t| t.is_finite())
            .min_by(f64::total_cmp)
    }

    #[inline(always)]
    pub(super) fn advances_in(
        &self,
        clock: crate::TweenClock,
        phase: crate::TweenUpdatePhase,
    ) -> bool {
        !self.paused
            && self.time_scale > 0.0
            && self.clock == clock
            && self.phase == phase
            && self.interruption().is_none()
    }

    #[inline]
    pub(super) fn interruption(&self) -> Option<TweenOutcome> {
        self.lease.as_ref()?.interruption()
    }

    /// The lease observers share, created the first time something asks for it.
    pub(super) fn observe(
        &mut self,
        callback_budget: &Arc<crate::capacity::CallbackBudget>,
    ) -> Arc<PlaybackLease> {
        if let Some(lease) = &self.lease {
            return lease.clone();
        }
        let lease = Arc::new(PlaybackLease::new(self.snapshot(), callback_budget.clone()));
        if let Some(retirement) = self.retirement.take() {
            lease
                .observers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .callbacks = retirement.callbacks;
        }
        self.lease = Some(lease.clone());
        lease
    }

    pub(super) fn completion_duration(&mut self) -> f64 {
        if self.duration().is_finite() {
            return self.duration();
        }
        // Complete the current directional leg of infinite repetitions. A
        // frozen child's scale affects advancement, not forced completion.
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if node.settings.repeat.legs == 0 {
                node.settings.repeat.legs =
                    self.times[i].map_or(1, |time| time.cycle.saturating_add(1));
            }
            if node.settings.time_scale == 0.0 {
                node.settings.time_scale = 1.0;
            }
        }
        for i in (0..self.nodes.len()).rev() {
            if matches!(self.nodes[i].content, NodeContent::Sequence) {
                self.nodes[i].duration = child_nodes(&self.nodes, i)
                    .map(|child| {
                        let node = &self.nodes[child];
                        node.at + node.settings.total_duration(node.duration)
                    })
                    .fold(0.0, f64::max);
            }
        }
        self.root_duration = total_duration(&self.nodes[0]);
        self.rebuild_captures();
        self.duration()
    }

    pub(super) fn prepare_completion(&mut self, limit: usize) -> Result<f64, TweenError> {
        let cursor = self.capture_cursor;
        self.completion_backup.clear();
        self.completion_backup.extend(self.nodes.iter().map(|node| {
            (
                node.settings.repeat.legs,
                node.settings.time_scale,
                node.duration,
            )
        }));
        let duration = self.completion_duration();
        if let Err(error) = self.count_callbacks(self.elapsed, duration, !self.started, limit) {
            for (node, &(legs, scale, duration)) in
                self.nodes.iter_mut().zip(&self.completion_backup)
            {
                node.settings.repeat.legs = legs;
                node.settings.time_scale = scale;
                node.duration = duration;
            }
            self.root_duration = total_duration(&self.nodes[0]);
            self.rebuild_captures();
            self.capture_cursor = cursor;
            return Err(error);
        }
        Ok(duration)
    }

    #[inline]
    pub fn duration(&self) -> f64 {
        self.root_duration
    }

    pub fn restore_baseline(
        &mut self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
    ) -> Result<(), TweenOutcome> {
        self.ordered_writes.clear();
        for &index in self.activation_order.iter().rev() {
            let node = &self.nodes[index];
            if !node.write_enabled {
                continue;
            }
            if let NodeContent::Leaf { baseline, .. } = &node.content {
                let restore_target = node.restoration();
                if self.has_world_targets {
                    self.ordered_writes.push((
                        index,
                        *baseline,
                        restore_target.hierarchy_depth(world)?,
                        self.ordered_writes.len(),
                    ));
                } else {
                    restore_target.write(world, outputs, baseline)?;
                }
            }
        }
        self.ordered_writes
            .sort_unstable_by_key(|&(_, _, depth, order)| (depth, order));
        for (index, value, _, _) in &self.ordered_writes {
            self.nodes[*index]
                .restoration()
                .write(world, outputs, value)?;
        }
        Ok(())
    }

    pub fn evaluate(
        &mut self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
        elapsed: f64,
        seek: bool,
    ) -> Result<bool, TweenOutcome> {
        self.check_targets(world)?;
        self.evaluate_staged(world, outputs, elapsed, seek, None)
    }

    pub(super) fn evaluate_staged(
        &mut self,
        world: &mut World,
        outputs: &mut crate::output::OutputQueue,
        elapsed: f64,
        seek: bool,
        staged_capture: Option<f64>,
    ) -> Result<bool, TweenOutcome> {
        if seek {
            self.restore_baseline(world, outputs)?;
        }
        if self.capture_cursor < self.capture_order.len() {
            self.capture_through(world, outputs, elapsed, staged_capture)?;
        }
        // Plain tweens have one leg, so they never cross into another.
        let repeat = &self.nodes[0].settings.repeat;
        if repeat.mode == TweenCycleMode::Restart
            && repeat.legs != 1
            && root_cycle(&self.nodes[0], elapsed) != root_cycle(&self.nodes[0], self.elapsed)
        {
            self.restore_baseline(world, outputs)?;
        }
        self.write_at(world, outputs, elapsed)?;
        self.elapsed = elapsed.min(self.duration());
        self.started = true;
        let complete = elapsed >= self.duration();
        if let Some(lease) = &self.lease {
            let cycle = self.times[0].map_or(0, |time| time.cycle);
            lease.publish_progress(self.elapsed, cycle);
        }
        Ok(complete)
    }

    /// This playback's state, computed on demand so unobserved roots pay nothing
    /// for it on each tick.
    pub fn snapshot(&self) -> TweenSnapshot {
        let duration = self.duration();
        let root = &self.nodes[0];
        let mut snapshot = TweenSnapshot {
            id: self.id,
            state: if self.paused {
                TweenPlaybackState::Paused
            } else if !self.started {
                TweenPlaybackState::Pending
            } else if self.elapsed < root.settings.delay {
                TweenPlaybackState::Delayed
            } else {
                TweenPlaybackState::Playing
            },
            elapsed: self.elapsed,
            duration,
            progress: if duration == 0.0 {
                f64::from(self.started)
            } else if duration.is_finite() {
                (self.elapsed / duration).clamp(0.0, 1.0)
            } else {
                0.0
            },
            cycle_progress: 0.,
            is_reversing: false,
            completed_cycles: 0,
            time_scale: self.time_scale,
            result: None,
        };
        if self.started && self.elapsed >= root.settings.delay {
            let cycle = sample_cycles(
                self.elapsed - root.settings.delay,
                root.duration,
                (root.settings.repeat.legs != 0).then_some(root.settings.repeat.legs),
            );
            snapshot.completed_cycles = cycle.completed_legs;
            snapshot.cycle_progress = f64::from(cycle.progress);
            snapshot.is_reversing = cycle.leg % 2 == 1
                && matches!(
                    root.settings.repeat.mode,
                    TweenCycleMode::Yoyo | TweenCycleMode::Rewind
                );
        }
        snapshot
    }

    /// The state observers should see, which can already hold a result from a
    /// retirement that happened outside the world.
    pub fn current_snapshot(&self) -> TweenSnapshot {
        match &self.lease {
            Some(lease) if lease.is_terminated() => lease.snapshot(),
            _ => self.snapshot(),
        }
    }

    pub fn update_snapshot(&self) {
        if let Some(lease) = &self.lease {
            lease.store(self.snapshot());
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        // Retirement terminates the lease before recycling these nodes.
        if let Some(lease) = self.lease.as_ref().filter(|lease| !lease.is_terminated()) {
            lease.store(self.snapshot());
            lease.terminate(TweenOutcome::SessionReset);
        }
    }
}

fn total_duration(root: &Node) -> f64 {
    if root.settings.repeat.legs == 0 {
        f64::INFINITY
    } else {
        root.settings.delay + root.duration * root.settings.repeat.legs as f64
    }
}

#[inline]
fn root_cycle(root: &Node, elapsed: f64) -> u64 {
    if elapsed < root.settings.delay {
        return 0;
    }
    cycle_leg(
        elapsed - root.settings.delay,
        root.duration,
        (root.settings.repeat.legs != 0).then_some(root.settings.repeat.legs),
    )
}
