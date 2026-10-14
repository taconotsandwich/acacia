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

use super::target::ResolvedTarget;

pub(super) enum NodeContent {
    Leaf {
        target: ResolvedTarget,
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
    pub at: f64,
    pub settings: TweenSettings,
    pub duration: f64,
    pub first_start: f64,
    pub content: NodeContent,
    pub children: Vec<usize>,
    pub has_callbacks: bool,
    depth: u8,
}

#[derive(Clone, Copy)]
struct NodeTime {
    content: f64,
    fraction: f32,
    mirror_ease: bool,
    cycle: u64,
}

pub(super) struct Playback {
    pub lease: Arc<PlaybackLease>,
    pub nodes: Vec<Node>,
    times: Vec<Option<NodeTime>>,
    capture_order: Vec<usize>,
    capture_cursor: usize,
    ordered_writes: Vec<(usize, TweenValue, u32)>,
    pub elapsed: f64,
    pub started: bool,
    pub callback_position: f64,
    pub callbacks_started: bool,
    pub paused: bool,
    pub time_scale: f64,
    pub sequence: u64,
    pub has_world_targets: bool,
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
        let mut capture_order: Vec<_> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                matches!(node.content, NodeContent::Leaf { from: None, .. }).then_some(i)
            })
            .collect();
        capture_order.sort_unstable_by(|a, b| {
            nodes[*a]
                .first_start
                .total_cmp(&nodes[*b].first_start)
                .then_with(|| a.cmp(b))
        });
        let count = nodes.len();
        let has_world_targets = nodes
            .iter()
            .any(|n| matches!(&n.content, NodeContent::Leaf { target, .. } if target.is_world()));
        Ok(Self {
            lease,
            nodes,
            times: vec![None; count],
            capture_order,
            capture_cursor: 0,
            ordered_writes: Vec::with_capacity(count),
            elapsed: 0.0,
            started: false,
            callback_position: 0.0,
            callbacks_started: false,
            paused: false,
            time_scale: clip.settings().time_scale,
            sequence,
            has_world_targets,
        })
    }

    pub fn validate_targets(&self, world: &World) -> Result<(), TweenOutcome> {
        for node in &self.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                target.read(world)?;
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
        self.capture_order
            .get(self.capture_cursor)
            .map(|&i| self.nodes[i].first_start)
            .filter(|t| t.is_finite())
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
        self.capture_order.clear();
        for i in 0..self.nodes.len() {
            if !matches!(self.nodes[i].content, NodeContent::Leaf { from: None, .. }) {
                continue;
            }
            let mut at = 0.0;
            let mut current = Some(i);
            while let Some(index) = current {
                let node = &self.nodes[index];
                let scale = if node.parent.is_none() {
                    1.0
                } else {
                    node.settings.time_scale
                };
                at = (node.settings.delay + at) / scale + node.at;
                current = node.parent;
            }
            self.nodes[i].first_start = at;
            self.capture_order.push(i);
        }
        self.capture_order.sort_unstable_by(|a, b| {
            self.nodes[*a]
                .first_start
                .total_cmp(&self.nodes[*b].first_start)
                .then_with(|| a.cmp(b))
        });
        self.capture_cursor = 0;
        self.duration()
    }

    pub fn duration(&self) -> f64 {
        let root = &self.nodes[0];
        if root.settings.repeat.legs == 0 {
            f64::INFINITY
        } else {
            root.settings.delay + root.duration * root.settings.repeat.legs as f64
        }
    }

    pub fn restore_baseline(&self, world: &mut World) -> Result<(), TweenOutcome> {
        for node in &self.nodes {
            if let NodeContent::Leaf {
                target, baseline, ..
            } = &node.content
            {
                target.write(world, *baseline)?;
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
        // Establish lazy start values in chronological order. Existing writers
        // reach each boundary before a new child reads its start value.
        while let Some(&index) = self.capture_order.get(self.capture_cursor) {
            let start = self.nodes[index].first_start;
            if start > elapsed || !start.is_finite() {
                break;
            }
            self.write_at(world, start)?;
            if let NodeContent::Leaf { target, from, .. } = &mut self.nodes[index].content {
                *from = Some(target.read(world)?);
            }
            self.capture_cursor += 1;
        }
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

    pub(super) fn write_at(&mut self, world: &mut World, elapsed: f64) -> Result<(), TweenOutcome> {
        if !self.has_world_targets {
            return self.sample_values(elapsed, |_, target, value| target.write(world, value));
        }
        let mut writes = core::mem::take(&mut self.ordered_writes);
        writes.clear();
        let result = self
            .sample_values(elapsed, |index, target, value| {
                writes.push((index, value, target.hierarchy_depth(world)?));
                Ok(())
            })
            .and_then(|()| {
                writes.sort_unstable_by_key(|&(index, _, depth)| (depth, index));
                for &(index, value, _) in &writes {
                    if let NodeContent::Leaf { target, .. } = &self.nodes[index].content {
                        target.write(world, value)?;
                    }
                }
                Ok(())
            });
        self.ordered_writes = writes;
        result
    }

    pub(super) fn sample_values(
        &mut self,
        elapsed: f64,
        mut visit: impl FnMut(usize, &ResolvedTarget, TweenValue) -> Result<(), TweenOutcome>,
    ) -> Result<(), TweenOutcome> {
        for (index, node) in self.nodes.iter().enumerate() {
            let (parent_time, inherited_mirror) = match node.parent {
                None => (elapsed, false),
                Some(parent) => match self.times[parent] {
                    Some(time) => (time.content - node.at, time.mirror_ease),
                    None => {
                        self.times[index] = None;
                        continue;
                    }
                },
            };
            let scale = if node.parent.is_none() {
                1.0
            } else {
                node.settings.time_scale
            };
            if parent_time < 0.0 || scale == 0.0 {
                self.times[index] = None;
                continue;
            }
            let active_time = parent_time * scale - node.settings.delay;
            if active_time < 0.0 {
                self.times[index] = None;
                continue;
            }
            let sample = sample_cycles(
                active_time,
                node.duration,
                (node.settings.repeat.legs != 0).then_some(node.settings.repeat.legs),
            );
            let reverse = sample.leg % 2 == 1
                && matches!(
                    node.settings.repeat.mode,
                    TweenCycleMode::Yoyo | TweenCycleMode::Rewind
                );
            let fraction = if reverse {
                1.0 - sample.progress
            } else {
                sample.progress
            };
            let mirror_ease =
                inherited_mirror ^ (reverse && node.settings.repeat.mode == TweenCycleMode::Yoyo);
            let content = if sample.completed {
                node.duration
            } else {
                active_time % node.duration
            };
            let time = NodeTime {
                content: if reverse {
                    node.duration - content
                } else {
                    content
                },
                fraction,
                mirror_ease,
                cycle: sample.leg,
            };
            self.times[index] = Some(time);
            if let NodeContent::Leaf {
                target,
                from: Some(from),
                to,
                effect,
                ..
            } = &node.content
            {
                let ease = |t| node.settings.ease.sample(t);
                let progress = if time.mirror_ease {
                    1.0 - ease(1.0 - time.fraction)
                } else {
                    ease(time.fraction)
                };
                let mut value = match effect {
                    Some(_) if time.fraction == 0.0 || time.fraction == 1.0 => Some(*from),
                    Some(effect) => effect.sample(*from, *to, progress, node.duration),
                    None => from.interpolate(*to, progress),
                }
                .ok_or(TweenOutcome::BindingInvalidated)?;
                if effect.is_none() && node.settings.repeat.mode == TweenCycleMode::Incremental {
                    value = incremental(value, *from, *to, time.cycle)
                        .ok_or(TweenOutcome::BindingInvalidated)?;
                }
                visit(index, target, value)?;
            }
        }
        Ok(())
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
        } else {
            TweenPlaybackState::Playing
        };
        snapshot.time_scale = self.time_scale;
        let root = &self.nodes[0];
        snapshot.completed_cycles = if self.elapsed < root.settings.delay {
            0
        } else {
            sample_cycles(
                self.elapsed - root.settings.delay,
                root.duration,
                (root.settings.repeat.legs != 0).then_some(root.settings.repeat.legs),
            )
            .completed_legs
        };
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
            let baseline = target.read(world).map_err(|_| TweenError::MissingBinding)?;
            if baseline.kind() != *kind {
                return Err(TweenError::TypeMismatch);
            }
            NodeContent::Leaf {
                target,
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
    let has_callbacks = matches!(content, NodeContent::Callback(_));
    let index = nodes.len();
    nodes.push(Node {
        parent,
        at,
        settings,
        duration,
        first_start: start,
        content,
        children: Vec::new(),
        has_callbacks,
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
    Ok(index)
}

fn incremental(
    value: TweenValue,
    from: TweenValue,
    to: TweenValue,
    cycle: u64,
) -> Option<TweenValue> {
    let count = cycle as f32;
    let result = match (value, from, to) {
        (TweenValue::F32(v), TweenValue::F32(a), TweenValue::F32(b)) => {
            TweenValue::F32(v + (b - a) * count)
        }
        (TweenValue::Vec2(v), TweenValue::Vec2(a), TweenValue::Vec2(b)) => {
            TweenValue::Vec2(v + (b - a) * count)
        }
        (TweenValue::Vec3(v), TweenValue::Vec3(a), TweenValue::Vec3(b)) => {
            TweenValue::Vec3(v + (b - a) * count)
        }
        (TweenValue::Vec4(v), TweenValue::Vec4(a), TweenValue::Vec4(b)) => {
            TweenValue::Vec4(v + (b - a) * count)
        }
        (TweenValue::Quat(v), TweenValue::Quat(a), TweenValue::Quat(b)) => {
            let (axis, angle) = (a.inverse() * b).to_axis_angle();
            TweenValue::Quat(v * glam::Quat::from_axis_angle(axis, angle * count))
        }
        _ => return None,
    };
    result.validated()
}
