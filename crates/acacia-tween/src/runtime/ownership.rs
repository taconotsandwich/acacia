use super::{TweenRuntime, advancement::Step, playback::NodeContent};
use crate::{TweenConflictPolicy, TweenOutcome, id::SlotId};
use acacia_ecs::World;

impl TweenRuntime {
    /// Root policy governs other roots. Within a composition, authored node
    /// order gives later overlapping children explicit write precedence.
    pub(super) fn claim(
        &mut self,
        world: &mut World,
        id: SlotId,
        through: f64,
        step: Option<Step>,
    ) -> bool {
        measure_stage!(Claims);
        if self.retire_interrupted_claim(world, id, step) {
            return false;
        }
        let Some(playback) = self.playbacks.get(id) else {
            return false;
        };
        // Scheduled advancement validated this root before entering its claims.
        if step.is_none() {
            if let Err(outcome) = playback.validate_targets(world) {
                self.retire_claim(world, id, outcome, step);
                return false;
            }
        }
        if playback.pending_activations == 0 {
            return true;
        }
        let policy = playback.nodes[0].settings.conflict;
        let count = playback.nodes.len();
        for index in 0..count {
            if self.retire_interrupted_claim(world, id, step) {
                return false;
            }
            self.claims.clear();
            self.claim_epoch = self.claim_epoch.wrapping_add(1);
            if self.claim_epoch == 0 {
                self.claim_seen.fill(0);
                self.claim_epoch = 1;
            }
            let baseline;
            {
                let node = &self.playbacks.get(id).expect("claimant retained").nodes[index];
                let NodeContent::Leaf {
                    target,
                    restore_target,
                    ..
                } = &node.content
                else {
                    continue;
                };
                if node.activated || !node.first_start.is_finite() || node.first_start > through {
                    continue;
                }
                baseline = match restore_target.capture_restoration(world) {
                    Ok(value) => value,
                    Err(outcome) => {
                        self.retire_claim(world, id, outcome, step);
                        return false;
                    }
                };
                if policy != TweenConflictPolicy::Coexist && self.playbacks.len() > 1 {
                    for (other_id, other_node) in self.ownership.candidates(target) {
                        measure_count!(candidates);
                        if other_id == id
                            || self.claim_seen[other_id.index as usize] == self.claim_epoch
                        {
                            continue;
                        }
                        let other = &self
                            .playbacks
                            .get(other_id)
                            .expect("indexed playback")
                            .nodes[other_node];
                        if !other.owned {
                            continue;
                        }
                        measure_count!(overlap_checks);
                        if matches!(&other.content,
                            NodeContent::Leaf { target: other, .. } if target.overlaps(other))
                        {
                            self.claim_seen[other_id.index as usize] = self.claim_epoch;
                            measure_count!(conflicts);
                            self.claims.push(other_id);
                            if policy == TweenConflictPolicy::Reject {
                                break;
                            }
                        }
                    }
                }
            }
            if self.retire_interrupted_claim(world, id, step) {
                return false;
            }
            self.claims
                .sort_unstable_by_key(|id| (id.index, id.generation));
            if policy == TweenConflictPolicy::Reject && !self.claims.is_empty() {
                self.retire_claim(world, id, TweenOutcome::ConflictRejected, step);
                return false;
            }
            for i in 0..self.claims.len() {
                // Retirement wakes native waiters synchronously. A previous
                // victim's waker can interrupt this claimant before the next.
                if self.retire_interrupted_claim(world, id, step) {
                    return false;
                }
                self.retire_claim(world, self.claims[i], TweenOutcome::Replaced, step);
            }
            if self.retire_interrupted_claim(world, id, step) {
                return false;
            }
            let node = &mut self.playbacks.get_mut(id).expect("claimant retained").nodes[index];
            node.activated = true;
            node.owned = true;
            node.write_enabled = true;
            if let NodeContent::Leaf { target, .. } = &node.content {
                self.ownership.activate(id, index, target);
            }
            if let NodeContent::Leaf {
                baseline: saved, ..
            } = &mut node.content
            {
                *saved = baseline;
            }
            let playback = self.playbacks.get_mut(id).expect("claimant retained");
            playback.activation_order.push(index);
            playback.pending_activations -= 1;
        }
        true
    }

    pub(super) fn final_writes(&mut self, id: SlotId) {
        let Some(playback) = self.playbacks.get(id) else {
            return;
        };
        if !playback.has_end_candidates {
            return;
        }
        let count = playback.nodes.len();
        for index in 0..count {
            let enabled = {
                let node = &self.playbacks.get(id).expect("retained playback").nodes[index];
                if !node.end_candidate || node.owned {
                    continue;
                }
                let NodeContent::Leaf { target, .. } = &node.content else {
                    continue;
                };
                !self
                    .ownership
                    .candidates(target)
                    .any(|(other_id, other_node)| {
                        let node = &self
                            .playbacks
                            .get(other_id)
                            .expect("indexed playback")
                            .nodes[other_node];
                        other_id != id
                            && node.owned
                            && matches!(&node.content,
                        NodeContent::Leaf { target: other, .. } if target.overlaps(other))
                    })
            };
            self.playbacks.get_mut(id).expect("retained playback").nodes[index].write_enabled =
                enabled;
        }
    }

    fn retire_claim(
        &mut self,
        world: &mut World,
        id: SlotId,
        outcome: TweenOutcome,
        step: Option<Step>,
    ) {
        if let Some(step) = step {
            // Existing owned fields were sampled at this boundary before any
            // claims. Bring an as-yet-unvisited victim's clock and markers up to
            // that same instant before publishing its terminal snapshot.
            if let Some(playback) = self.playbacks.get_mut(id) {
                if playback.last_step != self.step_sequence
                    && playback.started
                    && playback.advances_in(step.clock, step.phase)
                {
                    let previous = playback.elapsed;
                    let end = (previous + step.delta * playback.time_scale).min(f64::MAX);
                    playback.elapsed = end.min(playback.duration());
                    playback.update_snapshot();
                    let start = self.scheduled.len();
                    playback.collect_callbacks(previous, end, false, &mut self.scheduled);
                    for event in &mut self.scheduled[start..] {
                        event.at = step.at(event.at * step.delta);
                    }
                    playback.last_step = self.step_sequence;
                }
            }
            self.retire_scheduled(world, id, outcome, step.at(step.delta));
        } else {
            self.retire(world, id, outcome);
        }
    }

    fn retire_interrupted_claim(
        &mut self,
        world: &mut World,
        id: SlotId,
        step: Option<Step>,
    ) -> bool {
        let Some(outcome) = self
            .playbacks
            .get(id)
            .and_then(|playback| playback.interruption())
        else {
            return false;
        };
        self.retire_claim(world, id, outcome, step);
        true
    }
}
