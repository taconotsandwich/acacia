use super::{TweenRuntime, playback::NodeContent};
use crate::{TweenClock, TweenOutcome, TweenUpdatePhase, id::SlotId, value::TweenValue};
use acacia_ecs::World;

pub(super) struct WriteRecord {
    owner: SlotId,
    node: usize,
    value: TweenValue,
    depth: u32,
    order: usize,
}

impl TweenRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn stage_writes(
        &mut self,
        world: &mut World,
        delta: f64,
        clock: TweenClock,
        phase: TweenUpdatePhase,
        at: f64,
        sample_at: Option<f64>,
    ) {
        self.writes.clear();
        for &id in &self.ordered {
            if let Some(playback) = self.playbacks.get_mut(id) {
                playback.write_failed = false;
            }
        }
        for &(id, outcome, _) in &self.retiring {
            if outcome != TweenOutcome::Completed {
                if let Some(playback) = self.playbacks.get_mut(id) {
                    playback.write_failed = true;
                }
            }
        }
        for i in 0..self.ordered.len() {
            let id = self.ordered[i];
            let Some(playback) = self.playbacks.get_mut(id) else {
                continue;
            };
            if playback.write_failed
                || !playback.advances_in(clock, phase)
                || playback
                    .lease
                    .cancel_requested
                    .load(std::sync::atomic::Ordering::Acquire)
                || playback.lease.snapshot().result.is_some()
            {
                continue;
            }
            let next = sample_at.unwrap_or_else(|| {
                (playback.elapsed + delta * playback.time_scale).min(playback.duration())
            });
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
                playback.write_failed = true;
                self.retiring.push((id, outcome, at));
            }
        }
        self.writes
            .sort_unstable_by_key(|write| (write.depth, write.order));
        for write in self.writes.drain(..) {
            let Some(playback) = self.playbacks.get_mut(write.owner) else {
                continue;
            };
            measure_count!(failure_checks);
            if playback.write_failed {
                continue;
            }
            let NodeContent::Leaf { target, .. } = &playback.nodes[write.node].content else {
                continue;
            };
            if let Err(outcome) = target.write(world, write.value) {
                playback.write_failed = true;
                self.retiring.push((write.owner, outcome, at));
            }
        }
    }

    pub(super) fn flush_retirements(&mut self, world: &mut World) {
        // Collapse duplicate retirements before chronological sorting. A failed
        // final write wins over a sampled completion for the same root.
        self.retiring.sort_unstable_by(|a, b| {
            (a.0.index, a.0.generation, a.1 == TweenOutcome::Completed)
                .cmp(&(b.0.index, b.0.generation, b.1 == TweenOutcome::Completed))
                .then_with(|| a.2.total_cmp(&b.2))
        });
        self.retiring.dedup_by_key(|entry| entry.0);
        self.retiring.sort_unstable_by(|a, b| {
            a.2.total_cmp(&b.2).then_with(|| {
                self.playbacks
                    .get(a.0)
                    .map(|p| p.sequence)
                    .cmp(&self.playbacks.get(b.0).map(|p| p.sequence))
            })
        });
        for i in 0..self.retiring.len() {
            let (id, outcome, at) = self.retiring[i];
            self.retire_scheduled(world, id, outcome, at);
        }
        self.retiring.clear();
    }
}
