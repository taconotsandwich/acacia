use super::{TweenRuntime, playback::NodeContent};
use crate::{TweenClock, TweenOutcome, TweenUpdatePhase, pool::TweenId, value::TweenValue};
use acacia_ecs::World;

pub(super) struct WriteRecord {
    owner: TweenId,
    node: usize,
    value: TweenValue,
    depth: u32,
    order: usize,
}

impl TweenRuntime {
    pub(super) fn stage_writes(
        &mut self,
        world: &mut World,
        delta: f64,
        clock: TweenClock,
        phase: TweenUpdatePhase,
    ) {
        self.writes.clear();
        for i in 0..self.ordered.len() {
            let id = self.ordered[i];
            let Some(playback) = self.playbacks.get_mut(id) else {
                continue;
            };
            if !playback.advances_in(clock, phase)
                || playback
                    .lease
                    .cancel_requested
                    .load(std::sync::atomic::Ordering::Acquire)
                || playback.lease.snapshot().result.is_some()
            {
                continue;
            }
            let next = (playback.elapsed + delta * playback.time_scale).min(playback.duration());
            let result = playback.validate_targets(world).and_then(|()| {
                playback.sample_values(next, |node, target, value| {
                    self.writes.push(WriteRecord {
                        owner: id,
                        node,
                        value,
                        depth: target.hierarchy_depth(world)?,
                        order: self.writes.len(),
                    });
                    Ok(())
                })
            });
            if let Err(outcome) = result {
                self.retiring.push((id, outcome));
            }
        }
        self.writes
            .sort_unstable_by_key(|write| (write.depth, write.order));
        for write in self.writes.drain(..) {
            if self
                .retiring
                .iter()
                .any(|(id, outcome)| *id == write.owner && *outcome != TweenOutcome::Completed)
            {
                continue;
            }
            let Some(playback) = self.playbacks.get(write.owner) else {
                continue;
            };
            let NodeContent::Leaf { target, .. } = &playback.nodes[write.node].content else {
                continue;
            };
            if let Err(outcome) = target.write(world, write.value) {
                self.retiring.push((write.owner, outcome));
            }
        }
    }

    pub(super) fn flush_retirements(&mut self, world: &mut World) {
        // A failed final write takes precedence over a previously sampled end.
        for i in 0..self.retiring.len() {
            let (id, outcome) = self.retiring[i];
            if outcome != TweenOutcome::Completed {
                self.retire(world, id, outcome);
            }
        }
        for i in 0..self.retiring.len() {
            let (id, outcome) = self.retiring[i];
            self.retire(world, id, outcome);
        }
        self.retiring.clear();
    }
}
