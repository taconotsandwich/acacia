use std::sync::Arc;

use acacia_ecs::world::World;

use crate::{
    bindings::{ResolvedCallback, TweenBindings},
    clip::{ClipContent, TweenClip},
    error::TweenError,
    handle::{PlaybackLease, TweenPlaybackState},
    lifecycle::TweenOutcome,
    settings::{TweenCycleMode, TweenSettings},
    time::sample_cycles,
    value::TweenValue,
};

use super::{
    capture::{CaptureEvent, GroupOffset},
    target::ResolvedTarget,
};

pub(super) enum NodeContent {
    Leaf {
        target: ResolvedTarget,
        restore_target: Box<ResolvedTarget>,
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
    pub children: Vec<usize>,
    pub has_callbacks: bool,
    pub subtree_end: usize,
    pub offsets: Vec<GroupOffset>,
    pub warp: Option<super::warp::TimeWarp>,
    depth: u8,
}

#[derive(Clone, Copy)]
pub(super) struct NodeTime {
    pub content: f64,
    pub fraction: f32,
    pub mirror_ease: bool,
    pub cycle: u64,
}

pub(super) struct Playback {
    pub lease: Arc<PlaybackLease>,
    pub marker_reservations: Option<crate::capacity::CallbackReservation>,
    completion_backup: Vec<(u64, f64, f64)>,
    pub nodes: Vec<Node>,
    pub activation_order: Vec<usize>,
    pub(super) times: Vec<Option<NodeTime>>,
    pub(super) capture_order: Vec<CaptureEvent>,
    pub(super) capture_cursor: usize,
    pub(super) ordered_writes: Vec<(usize, TweenValue, u32, usize)>,
    pub elapsed: f64,
    pub last_step: u64,
    pub started: bool,
    pub callback_position: f64,
    pub callbacks_started: bool,
    pub paused: bool,
    pub time_scale: f64,
    pub sequence: u64,
    pub has_world_targets: bool,
    pub has_warps: bool,
}

impl Playback {
    pub fn compile(
        world: &World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        lease: Arc<PlaybackLease>,
        sequence: u64,
    ) -> Result<Self, TweenError> {
        Self::compile_mode(world, clip, bindings, lease, sequence, false)
    }

    pub(super) fn compile_mode(
        world: &World,
        clip: &TweenClip,
        bindings: &TweenBindings,
        lease: Arc<PlaybackLease>,
        sequence: u64,
        preview: bool,
    ) -> Result<Self, TweenError> {
        let mut nodes = Vec::new();
        compile_node(
            world,
            clip,
            bindings,
            &mut nodes,
            preview,
            CompilePlacement {
                parent: None,
                at: 0.0,
                start: 0.0,
                scale: 1.0,
            },
        )?;
        super::capture::prepare_offsets(&mut nodes);
        let count = nodes.len();
        let writes = count + nodes.iter().map(|node| node.offsets.len()).sum::<usize>();
        let has_world_targets = nodes
            .iter()
            .any(|n| matches!(&n.content, NodeContent::Leaf { target, .. } if target.is_world()));
        let has_warps = nodes.iter().any(|node| node.warp.is_some());
        let mut activation_order = Vec::with_capacity(count);
        if preview {
            activation_order.extend(nodes.iter().enumerate().filter_map(|(i, node)| {
                matches!(node.content, NodeContent::Leaf { .. }).then_some(i)
            }));
        }
        let mut playback = Self {
            lease,
            marker_reservations: None,
            completion_backup: Vec::with_capacity(count),
            nodes,
            activation_order,
            times: vec![None; count],
            capture_order: Vec::with_capacity(count * 2),
            capture_cursor: 0,
            ordered_writes: Vec::with_capacity(writes),
            elapsed: 0.0,
            last_step: u64::MAX,
            started: false,
            callback_position: 0.0,
            callbacks_started: false,
            paused: false,
            time_scale: clip.settings().time_scale,
            sequence,
            has_world_targets,
            has_warps,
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
                target.set_output_owner(self.lease.identity());
                restore_target.set_output_owner(self.lease.identity());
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
        if seek {
            self.restore_baseline(world)?;
        }
        self.capture_through(world, elapsed)?;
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

    pub fn update_snapshot(&self) {
        let mut snapshot = self.lease.snapshot();
        snapshot.elapsed = self.elapsed;
        snapshot.duration = self.duration();
        snapshot.progress = if snapshot.duration == 0.0 {
            f64::from(self.started)
        } else if snapshot.duration.is_finite() {
            (self.elapsed / snapshot.duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        snapshot.state = if self.paused {
            TweenPlaybackState::Paused
        } else if !self.started {
            TweenPlaybackState::Pending
        } else if self.elapsed < self.nodes[0].settings.delay {
            TweenPlaybackState::Delayed
        } else {
            TweenPlaybackState::Playing
        };
        snapshot.time_scale = self.time_scale;
        let root = &self.nodes[0];
        if !self.started || self.elapsed < root.settings.delay {
            snapshot.completed_cycles = 0;
            snapshot.cycle_progress = 0.;
            snapshot.is_reversing = false;
        } else {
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
        self.lease.store(snapshot);
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.lease.terminate(TweenOutcome::SessionReset);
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

struct CompilePlacement {
    parent: Option<usize>,
    at: f64,
    start: f64,
    scale: f64,
}

fn compile_node(
    world: &World,
    clip: &TweenClip,
    bindings: &TweenBindings,
    nodes: &mut Vec<Node>,
    preview: bool,
    placement: CompilePlacement,
) -> Result<usize, TweenError> {
    let CompilePlacement {
        parent,
        at,
        start: parent_start,
        scale: parent_scale,
    } = placement;
    let depth = parent.map_or(0, |p| nodes[p].depth + 1);
    if depth > 64 || nodes.len() >= 65_536 {
        return Err(TweenError::InvalidComposition);
    }
    let settings = clip.settings().clone();
    let scale = parent_scale
        * if parent.is_none() {
            1.0
        } else {
            settings.time_scale
        };
    let start = if scale == 0.0 {
        f64::INFINITY
    } else {
        parent_start + settings.delay / scale
    };
    let duration = clip.content_duration();
    settings.validate(duration)?;
    let content = match &clip.node.content {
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
                restore_target: Box::new(restore_target),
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
    let warp = if matches!(content, NodeContent::Sequence) {
        super::warp::TimeWarp::compile(&settings.ease)?
    } else {
        None
    };
    if warp.is_some() && !duration.is_finite() {
        return Err(TweenError::InvalidTime);
    }
    let has_callbacks = matches!(content, NodeContent::Callback(_));
    let index = nodes.len();
    nodes.push(Node {
        parent,
        activated: preview,
        owned: preview,
        write_enabled: preview,
        end_candidate: false,
        at,
        settings,
        duration,
        first_start: start,
        content,
        children: Vec::new(),
        has_callbacks,
        subtree_end: 0,
        offsets: Vec::new(),
        warp,
        depth,
    });
    if let ClipContent::Sequence { children, .. } = &clip.node.content {
        for placement in children.iter() {
            let child_start = if scale == 0.0 {
                f64::INFINITY
            } else {
                start + placement.at / scale
            };
            let child = compile_node(
                world,
                &placement.clip,
                bindings,
                nodes,
                preview,
                CompilePlacement {
                    parent: Some(index),
                    at: placement.at,
                    start: child_start,
                    scale,
                },
            )?;
            nodes[index].children.push(child);
            nodes[index].has_callbacks |= nodes[child].has_callbacks;
        }
    }
    nodes[index].subtree_end = nodes.len();
    Ok(index)
}
