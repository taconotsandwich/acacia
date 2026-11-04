use std::sync::Arc;

use acacia_ecs::world::World;

use crate::{
    bindings::{ResolvedCallback, TweenBindings},
    clip::{ClipContent, TweenClip},
    error::TweenError,
    handle::{PlaybackLease, TweenPlaybackState, TweenSnapshot},
    id::TweenId,
    lifecycle::TweenOutcome,
    settings::{TweenCycleMode, TweenSettings},
    time::sample_cycles,
    value::TweenValue,
};

use super::{
    capture::{CaptureEvent, GroupOffset},
    target::ResolvedTarget,
};

// Inline storage lets the bounded node pool reuse restoration targets without
// allocating one box per leaf on each replay.
#[allow(clippy::large_enum_variant)]
pub(super) enum NodeContent {
    Leaf {
        target: ResolvedTarget,
        restore_target: ResolvedTarget,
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
    pub children: Arc<[usize]>,
    pub has_callbacks: bool,
    pub subtree_end: usize,
    pub offsets: Vec<GroupOffset>,
    pub warp: Option<Arc<super::warp::TimeWarp>>,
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
    pub marker_reservations: Option<crate::capacity::CallbackReservation>,
    pub(super) completion_backup: Vec<(u64, f64, f64)>,
    pub nodes: Vec<Node>,
    pub activation_order: Vec<usize>,
    pub(super) times: Vec<Option<NodeTime>>,
    pub(super) capture_order: Vec<CaptureEvent>,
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
    guarded_by_structure: bool,
    checked_at_epoch: Option<u64>,
}

impl Playback {
    pub fn compile(
        world: &World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        sequence: u64,
        storage: &mut super::storage::Storage,
    ) -> Result<Self, TweenError> {
        Self::compile_storage(world, clip, bindings, sequence, false, storage)
    }

    pub(super) fn compile_mode(
        world: &World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        sequence: u64,
        preview: bool,
    ) -> Result<Self, TweenError> {
        Self::compile_storage(
            world,
            clip,
            bindings,
            sequence,
            preview,
            &mut Default::default(),
        )
    }

    fn compile_storage(
        world: &World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        sequence: u64,
        preview: bool,
        storage: &mut super::storage::Storage,
    ) -> Result<Self, TweenError> {
        measure_stage!(Instantiation);
        let prepared = clip.prepared()?;
        let super::storage::Storage {
            nodes,
            completion_backup,
            activation_order,
            times,
            capture_order,
            ordered_writes,
        } = storage;
        nodes.reserve(prepared.nodes.len());
        for template in &prepared.nodes {
            nodes.push(instantiate_node(world, template, bindings, preview)?);
        }
        super::capture::prepare_offsets(nodes);
        let count = nodes.len();
        let writes = count + nodes.iter().map(|node| node.offsets.len()).sum::<usize>();
        let has_world_targets = nodes
            .iter()
            .any(|n| matches!(&n.content, NodeContent::Leaf { target, .. } if target.is_world()));
        let has_warps = nodes.iter().any(|node| node.warp.is_some());
        let guarded_by_structure = nodes.iter().all(|node| match &node.content {
            NodeContent::Leaf { target, .. } => target.is_guarded_by_structure(),
            _ => true,
        });
        activation_order.reserve(count);
        completion_backup.reserve(count);
        times.resize(count, None);
        capture_order.reserve(count * 2);
        ordered_writes.reserve(writes);
        if preview {
            activation_order.extend(nodes.iter().enumerate().filter_map(|(i, node)| {
                matches!(node.content, NodeContent::Leaf { .. }).then_some(i)
            }));
        }
        let mut playback = Self {
            id: TweenId::INVALID,
            lease: None,
            marker_reservations: None,
            completion_backup: std::mem::take(completion_backup),
            nodes: std::mem::take(nodes),
            activation_order: std::mem::take(activation_order),
            times: std::mem::take(times),
            capture_order: std::mem::take(capture_order),
            capture_cursor: 0,
            ordered_writes: std::mem::take(ordered_writes),
            elapsed: 0.0,
            last_step: u64::MAX,
            write_failed: false,
            started: false,
            callback_position: 0.0,
            callbacks_started: false,
            paused: false,
            time_scale: clip.settings().time_scale,
            sequence,
            has_world_targets,
            has_warps,
            guarded_by_structure,
            checked_at_epoch: None,
        };
        playback.rebuild_captures();
        Ok(playback)
    }

    pub(super) fn write_capacity(&self) -> usize {
        self.nodes.len()
            + self
                .nodes
                .iter()
                .map(|node| node.offsets.len())
                .sum::<usize>()
    }

    pub(super) fn new_outputs(&self, world: &World) -> usize {
        let queue = world.get_resource::<crate::output::OutputQueue>();
        self.nodes
            .iter()
            .filter(|node| match &node.content {
                NodeContent::Leaf { target, .. } => target.output().is_some_and(|output| {
                    queue.as_ref().is_none_or(|q| !q.contains(output.state.id))
                }),
                _ => false,
            })
            .count()
    }
    pub(super) fn output_count(&self) -> usize {
        self.nodes.iter().filter(|node| matches!(&node.content, NodeContent::Leaf { target, .. } if target.output().is_some())).count()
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
                restore_target.set_output_owner(self.id);
            }
        }
    }

    pub(super) fn prepare_targets(&mut self, world: &mut World) -> Result<(), TweenError> {
        for node in &mut self.nodes {
            if let NodeContent::Leaf {
                target,
                restore_target,
                ..
            } = &mut node.content
            {
                target.prepare(world)?;
                restore_target.prepare(world)?;
            }
        }
        Ok(())
    }

    pub fn validate_targets(&self, world: &World) -> Result<(), TweenOutcome> {
        for node in &self.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                target.validate(world)?;
            }
        }
        Ok(())
    }

    /// The check each root gets every step and on every maintenance pass. Targets
    /// only a structural change can invalidate skip it until one happens. A
    /// non-finite value written directly to such a target goes unnoticed: a
    /// running playback overwrites it, and a paused one leaves it in place.
    pub(super) fn validate_at_epoch(
        &mut self,
        world: &World,
        epoch: u64,
    ) -> Result<(), TweenOutcome> {
        if self.guarded_by_structure && self.checked_at_epoch == Some(epoch) {
            return Ok(());
        }
        measure_count!(target_checks);
        self.validate_targets(world)?;
        self.checked_at_epoch = Some(epoch);
        Ok(())
    }

    pub fn conflicts(&self, other: &Self) -> bool {
        self.nodes.iter().any(|node| {
            let NodeContent::Leaf { target, .. } = &node.content else {
                return false;
            };
            other.nodes.iter().any(|other| {
                matches!(&other.content,
                NodeContent::Leaf { target: other, .. } if target.overlaps(other))
            })
        })
    }

    pub(super) fn next_capture_time(&self) -> Option<f64> {
        let capture = self
            .capture_order
            .get(self.capture_cursor)
            .map(|event| event.at);
        let activation = self
            .nodes
            .iter()
            .filter(|node| !node.activated && matches!(node.content, NodeContent::Leaf { .. }))
            .map(|node| node.first_start)
            .min_by(f64::total_cmp);
        capture
            .into_iter()
            .chain(activation)
            .filter(|t| t.is_finite())
            .min_by(f64::total_cmp)
    }

    pub(super) fn advances_in(
        &self,
        clock: crate::TweenClock,
        phase: crate::TweenUpdatePhase,
    ) -> bool {
        !self.paused
            && self.time_scale > 0.0
            && self.nodes[0].settings.clock == clock
            && self.nodes[0].settings.update_phase == phase
            && self.interruption().is_none()
    }

    pub(super) fn interruption(&self) -> Option<TweenOutcome> {
        let lease = self.lease.as_ref()?;
        lease
            .snapshot()
            .result
            .map(|result| result.outcome)
            .or_else(|| {
                lease
                    .cancel_requested
                    .load(std::sync::atomic::Ordering::Acquire)
                    .then_some(TweenOutcome::Canceled)
            })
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
                self.nodes[i].duration = self.nodes[i]
                    .children
                    .iter()
                    .map(|&child| {
                        let node = &self.nodes[child];
                        node.at + node.settings.total_duration(node.duration)
                    })
                    .fold(0.0, f64::max);
            }
        }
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
            self.rebuild_captures();
            self.capture_cursor = cursor;
            return Err(error);
        }
        Ok(duration)
    }

    pub fn duration(&self) -> f64 {
        let root = &self.nodes[0];
        if root.settings.repeat.legs == 0 {
            f64::INFINITY
        } else {
            root.settings.delay + root.duration * root.settings.repeat.legs as f64
        }
    }

    pub fn restore_baseline(&mut self, world: &mut World) -> Result<(), TweenOutcome> {
        self.ordered_writes.clear();
        for &index in self.activation_order.iter().rev() {
            let node = &self.nodes[index];
            if !node.write_enabled {
                continue;
            }
            if let NodeContent::Leaf {
                restore_target,
                baseline,
                ..
            } = &node.content
            {
                if self.has_world_targets {
                    self.ordered_writes.push((
                        index,
                        *baseline,
                        restore_target.hierarchy_depth(world)?,
                        self.ordered_writes.len(),
                    ));
                } else {
                    restore_target.write(world, *baseline)?;
                }
            }
        }
        self.ordered_writes
            .sort_unstable_by_key(|&(_, _, depth, order)| (depth, order));
        for &(index, value, _, _) in &self.ordered_writes {
            if let NodeContent::Leaf { restore_target, .. } = &self.nodes[index].content {
                restore_target.write(world, value)?;
            }
        }
        Ok(())
    }

    pub fn evaluate(
        &mut self,
        world: &mut World,
        elapsed: f64,
        seek: bool,
    ) -> Result<bool, TweenOutcome> {
        self.validate_targets(world)?;
        self.evaluate_staged(world, elapsed, seek, None)
    }

    pub(super) fn evaluate_staged(
        &mut self,
        world: &mut World,
        elapsed: f64,
        seek: bool,
        staged_capture: Option<f64>,
    ) -> Result<bool, TweenOutcome> {
        if seek {
            self.restore_baseline(world)?;
        }
        self.capture_through(world, elapsed, staged_capture)?;
        let old_cycle = root_cycle(&self.nodes[0], self.elapsed);
        let new_cycle = root_cycle(&self.nodes[0], elapsed);
        if new_cycle != old_cycle && self.nodes[0].settings.repeat.mode == TweenCycleMode::Restart {
            self.restore_baseline(world)?;
        }
        self.write_at(world, elapsed)?;
        self.elapsed = elapsed.min(self.duration());
        self.started = true;
        let complete = elapsed >= self.duration();
        self.update_snapshot();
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
        self.lease
            .as_ref()
            .map_or_else(|| self.snapshot(), |lease| lease.snapshot())
    }

    pub fn update_snapshot(&self) {
        if let Some(lease) = &self.lease {
            lease.store(self.snapshot());
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if let Some(lease) = &self.lease {
            lease.terminate(TweenOutcome::SessionReset);
        }
    }
}

fn root_cycle(root: &Node, elapsed: f64) -> u64 {
    if elapsed < root.settings.delay {
        return 0;
    }
    sample_cycles(
        elapsed - root.settings.delay,
        root.duration,
        (root.settings.repeat.legs != 0).then_some(root.settings.repeat.legs),
    )
    .leg
}

fn instantiate_node(
    world: &World,
    template: &super::definition::PreparedNode,
    bindings: &TweenBindings,
    preview: bool,
) -> Result<Node, TweenError> {
    let content = match &template.content {
        ClipContent::To {
            target,
            kind,
            from,
            to,
            effect,
            ..
        } => {
            let target = ResolvedTarget::new(world, bindings.target(target, *kind)?, *kind)?;
            if effect.is_none()
                && (!target.accepts(*to) || from.is_some_and(|value| !target.accepts(value)))
            {
                return Err(TweenError::InvalidValue);
            }
            target
                .validate(world)
                .map_err(|_| TweenError::MissingBinding)?;
            let restore_target = if matches!(&target.binding, crate::target::TargetBinding::Channels { mask, .. } if mask.count_ones() > 1)
                || target.has_adapter()
            {
                target.restoration_target(world)?
            } else {
                ResolvedTarget::new(world, target.binding.clone(), target.kind)?
            };
            let baseline = restore_target
                .read(world)
                .map_err(|_| TweenError::MissingBinding)?;
            NodeContent::Leaf {
                target,
                restore_target,
                baseline,
                from: *from,
                to: *to,
                effect: *effect,
            }
        }
        ClipContent::Delay(_) => NodeContent::Delay,
        ClipContent::Callback(_) if preview => NodeContent::Delay,
        ClipContent::Callback(callback) => NodeContent::Callback(bindings.callback(callback)?),
        ClipContent::Sequence { .. } => NodeContent::Sequence,
    };
    Ok(Node {
        parent: template.parent,
        activated: preview,
        owned: preview,
        write_enabled: preview,
        end_candidate: false,
        at: template.at,
        settings: template.settings.clone(),
        duration: template.duration,
        first_start: 0., // Rebuilt from the prepared hierarchy below.
        content,
        children: template.children.clone(),
        has_callbacks: !preview && template.has_callbacks,
        subtree_end: template.subtree_end,
        offsets: Vec::new(),
        warp: template.warp.clone(),
    })
}
