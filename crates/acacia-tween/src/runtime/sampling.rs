use super::{
    playback::{NodeContent, NodeTime, Playback},
    target::ResolvedTarget,
};
use crate::{
    TweenCycleMode, TweenOutcome,
    output::queue::OutputQueue,
    time::{remainder, sample_cycles},
    value_ops,
};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, Vector4};
use acacia_ecs::World;
use acacia_value::Value;

impl Playback {
    #[inline(always)]
    pub(super) fn write_at(
        &mut self,
        world: &mut World,
        outputs: &mut OutputQueue,
        elapsed: f64,
    ) -> Result<(), TweenOutcome> {
        self.write_sample(world, outputs, elapsed, None, None)
    }

    pub(super) fn write_group_endpoint(
        &mut self,
        world: &mut World,
        outputs: &mut OutputQueue,
        elapsed: f64,
        group: usize,
    ) -> Result<(), TweenOutcome> {
        self.write_sample(world, outputs, elapsed, Some(group), None)
    }

    pub(super) fn write_group_start(
        &mut self,
        world: &mut World,
        outputs: &mut OutputQueue,
        elapsed: f64,
        group: usize,
    ) -> Result<(), TweenOutcome> {
        self.write_sample(world, outputs, elapsed, None, Some(group))
    }

    /// Inlined so each caller's choice of endpoint and start folds away, above all
    /// the plain step's, which has neither.
    #[inline(always)]
    fn write_sample(
        &mut self,
        world: &mut World,
        outputs: &mut OutputQueue,
        elapsed: f64,
        endpoint: Option<usize>,
        start: Option<usize>,
    ) -> Result<(), TweenOutcome> {
        let id = self.id;
        if !self.has_world_targets {
            return self.sample_values_for(elapsed, endpoint, start, |_, target, value| {
                target.write(world, outputs, id, value)
            });
        }
        let mut writes = core::mem::take(&mut self.ordered_writes);
        writes.clear();
        let result = self
            .sample_values_for(elapsed, endpoint, start, |index, target, value| {
                writes.push((index, value.clone(), target.hierarchy_depth(world)?, writes.len()));
                Ok(())
            })
            .and_then(|()| {
                writes.sort_unstable_by_key(|&(_, _, depth, order)| (depth, order));
                for (index, value, _, _) in &writes {
                    if let NodeContent::Leaf { target, .. } = &self.nodes[*index].content {
                        target.write(world, outputs, id, value)?;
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
        visit: impl FnMut(usize, &ResolvedTarget, &Value) -> Result<(), TweenOutcome>,
    ) -> Result<(), TweenOutcome> {
        self.sample_values_for(elapsed, None, None, visit)
    }

    #[inline(always)]
    fn sample_values_for(
        &mut self,
        elapsed: f64,
        endpoint: Option<usize>,
        start: Option<usize>,
        mut visit: impl FnMut(usize, &ResolvedTarget, &Value) -> Result<(), TweenOutcome>,
    ) -> Result<(), TweenOutcome> {
        for (index, node) in self.nodes.iter().enumerate() {
            let scale = if node.parent.is_none() {
                1.
            } else {
                node.settings.time_scale
            };
            let (parent_time, inherited_mirror) = if endpoint.or(start) == Some(index) {
                (
                    (if start.is_some() { 0. } else { node.duration } + node.settings.delay) / scale,
                    false,
                )
            } else {
                match node.parent {
                    None => (elapsed, false),
                    Some(parent) => match self.times[parent] {
                        Some(time) => (time.content - node.at, time.mirror_ease),
                        None => {
                            self.times[index] = None;
                            continue;
                        }
                    },
                }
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
            let mut sample = sample_cycles(
                active_time,
                node.duration,
                if endpoint == Some(index) {
                    Some(1)
                } else {
                    (node.settings.repeat.legs != 0).then_some(node.settings.repeat.legs)
                },
            );
            if start.is_some_and(|group| index >= group && index < self.nodes[group].subtree_end) && node.duration == 0.
            {
                sample.leg = 0;
                sample.progress = 0.;
            }
            let reverse = sample.leg % 2 == 1
                && matches!(node.settings.repeat.mode, TweenCycleMode::Yoyo | TweenCycleMode::Rewind);
            let fraction = if reverse {
                1.0 - sample.progress
            } else {
                sample.progress
            };
            let mirror_ease = inherited_mirror ^ (reverse && node.settings.repeat.mode == TweenCycleMode::Yoyo);
            let content = if sample.completed {
                node.duration
            } else {
                remainder(active_time, node.duration)
            };
            let mut time = NodeTime {
                content: if reverse { node.duration - content } else { content },
                fraction,
                mirror_ease,
                cycle: sample.leg,
            };
            if node.warp.is_some() && node.duration > 0. {
                let progress = if sample.completed {
                    1.
                } else {
                    remainder(active_time, node.duration) / node.duration
                };
                let fraction = if reverse { 1. - progress } else { progress };
                time.content = super::warp::TimeWarp::sample(&node.settings, fraction, mirror_ease) * node.duration;
            }
            self.times[index] = Some(time);
            if endpoint.is_some_and(|group| index < group || index >= self.nodes[group].subtree_end) {
                continue;
            }
            // Establish the group's carried pose before its child writes. This
            // also holds the preceding iteration's endpoint through leading delays.
            if matches!(node.content, NodeContent::Sequence)
                && (node.settings.repeat.mode == TweenCycleMode::Incremental || node.warp.is_some())
            {
                for leaf in index + 1..node.subtree_end {
                    let child = &self.nodes[leaf];
                    if !child.write_enabled {
                        continue;
                    }
                    let Some(offset) = child.offsets.iter().find(|offset| offset.group == index) else {
                        continue;
                    };
                    if let (Some(from), NodeContent::Leaf { target, .. }) = (&offset.from, &child.content) {
                        if offset.to.is_none() && node.settings.repeat.mode == TweenCycleMode::Incremental {
                            continue;
                        }
                        let value = if let Value::Color(c) = from {
                            let lin = self.apply_color_group_offsets(leaf, c.to_linear().to_glam(), Some(index))?;
                            if !lin.is_finite() {
                                return Err(TweenOutcome::BindingInvalidated);
                            }
                            Value::Color(Color::from_linear(
                                lin.clamp(glam::Vec4::ZERO, glam::Vec4::ONE).to_script(),
                            ))
                        } else {
                            self.apply_group_offsets(leaf, from.clone(), Some(index))?
                        };
                        visit(leaf, target, &value)?;
                    }
                }
            }
            if !node.write_enabled {
                continue;
            }
            if let NodeContent::Leaf {
                target,
                from: Some(from),
                to,
                effect,
                ..
            } = &node.content
            {
                let ease = |t| node.settings.evaluate(t);
                let progress = if time.mirror_ease {
                    1.0 - ease(1.0 - time.fraction)
                } else {
                    ease(time.fraction)
                };
                if let (None, Value::Color(a), Value::Color(b)) = (effect, from, to) {
                    let has_incremental = node.settings.repeat.mode == TweenCycleMode::Incremental && time.cycle != 0;
                    let has_group_offset = !node.offsets.is_empty();
                    let value = if !has_incremental && !has_group_offset && progress == 0.0 {
                        from.clone()
                    } else if !has_incremental && !has_group_offset && progress == 1.0 {
                        to.clone()
                    } else {
                        let a_lin = a.to_linear();
                        let b_lin = b.to_linear();
                        let mut lin = a_lin + (b_lin - a_lin) * progress;
                        if has_incremental {
                            lin += (b_lin - a_lin) * (time.cycle as f32);
                        }
                        if has_group_offset {
                            lin = self.apply_color_group_offsets(index, lin.to_glam(), None)?.to_script();
                        }
                        if !lin.is_finite() {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        Value::Color(Color::from_linear(lin.clamp(Vector4::ZERO, Vector4::ONE)))
                    };
                    visit(index, target, &value)?;
                    continue;
                }
                let mut value = match effect {
                    Some(_) if time.fraction == 0.0 || time.fraction == 1.0 => from.clone(),
                    Some(effect) => effect
                        .sample(from, to, progress, node.duration)
                        .ok_or(TweenOutcome::BindingInvalidated)?,
                    None => {
                        if from.shape() != to.shape() {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        let sampled = from.interpolate(to, progress);
                        if !sampled.is_finite() {
                            return Err(TweenOutcome::BindingInvalidated);
                        }
                        sampled
                    }
                };
                if let (Some(_), Value::Color(sampled)) = (effect, &value)
                    && !node.offsets.is_empty()
                {
                    let lin = self.apply_color_group_offsets(index, sampled.to_linear().to_glam(), None)?;
                    if !lin.is_finite() {
                        return Err(TweenOutcome::BindingInvalidated);
                    }
                    value = Value::Color(Color::from_linear(
                        lin.clamp(glam::Vec4::ZERO, glam::Vec4::ONE).to_script(),
                    ));
                    visit(index, target, &value)?;
                    continue;
                }
                if effect.is_none() && node.settings.repeat.mode == TweenCycleMode::Incremental {
                    value = incremental(value, from, to, time.cycle).ok_or(TweenOutcome::BindingInvalidated)?;
                }
                if !node.offsets.is_empty() {
                    value = self.apply_group_offsets(index, value, None)?;
                }
                visit(index, target, &value)?;
            }
        }
        Ok(())
    }

    fn apply_color_group_offsets(
        &self,
        leaf: usize,
        mut lin: glam::Vec4,
        through: Option<usize>,
    ) -> Result<glam::Vec4, TweenOutcome> {
        for offset in &self.nodes[leaf].offsets {
            if self.nodes[offset.group].settings.repeat.mode != TweenCycleMode::Incremental {
                continue;
            }
            if through.is_some_and(|group| offset.group > group) {
                continue;
            }
            if let (Some(Value::Color(ga)), Some(Value::Color(gb)), Some(time)) =
                (&offset.from, &offset.to, self.times[offset.group])
            {
                lin += (gb.to_linear() - ga.to_linear()).to_glam() * (time.cycle as f32);
            }
        }
        Ok(lin)
    }

    fn apply_group_offsets(
        &self,
        leaf: usize,
        mut value: Value,
        through: Option<usize>,
    ) -> Result<Value, TweenOutcome> {
        for offset in &self.nodes[leaf].offsets {
            if self.nodes[offset.group].settings.repeat.mode != TweenCycleMode::Incremental {
                continue;
            }
            if through.is_some_and(|group| offset.group > group) {
                continue;
            }
            if let (Some(from), Some(to), Some(time)) = (&offset.from, &offset.to, self.times[offset.group]) {
                value = incremental(value, from, to, time.cycle).ok_or(TweenOutcome::BindingInvalidated)?;
            }
        }
        Ok(value)
    }
}

pub(super) fn incremental(value: Value, from: &Value, to: &Value, cycle: u64) -> Option<Value> {
    let count = cycle as f32;
    let result = match (value, from, to) {
        (Value::Float(v), Value::Float(a), Value::Float(b)) => {
            Value::from_f32((v as f32) + (*b as f32 - *a as f32) * count)
        }
        (Value::Vec2(v), Value::Vec2(a), Value::Vec2(b)) => Value::Vec2(v + (*b - *a) * count),
        (Value::Vec3(v), Value::Vec3(a), Value::Vec3(b)) => Value::Vec3(v + (*b - *a) * count),
        (Value::Vec4(v), Value::Vec4(a), Value::Vec4(b)) => Value::Vec4(v + (*b - *a) * count),
        (Value::Color(v), Value::Color(a), Value::Color(b)) => {
            let lin = (v.to_linear() + (b.to_linear() - a.to_linear()) * count).clamp(Vector4::ZERO, Vector4::ONE);
            Value::Color(Color::from_linear(lin))
        }
        (Value::Quat(v), Value::Quat(a), Value::Quat(b)) => {
            let (axis, angle) = (a.inverse() * *b).to_axis_angle();
            Value::Quat(v * glam::Quat::from_axis_angle(axis, angle * count))
        }
        _ => return None,
    };
    value_ops::validated(result)
}
