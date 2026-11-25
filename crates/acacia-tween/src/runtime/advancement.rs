use acacia_ecs::World;

use super::TweenRuntime;
use crate::{TweenClock, TweenError, TweenOutcome, TweenUpdatePhase};

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../tests/runtime/advancement.rs"]
mod tests;

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub(super) delta: f64,
    offset: f64,
    frame_delta: f64,
    pub(super) clock: TweenClock,
    pub(super) phase: TweenUpdatePhase,
    capture: bool,
    world_targets: bool,
    /// The domain's schedule rules out any root reaching its end in this step.
    quiet: bool,
}

/// What the last scan of one update domain found, good until a root changes.
#[derive(Clone, Copy, Default)]
pub(super) struct DomainSchedule {
    scanned_at: u64,
    /// Domain seconds in which no root can start, capture or end.
    quiet_for: f64,
    world_targets: bool,
}

impl DomainSchedule {
    /// Each root accumulates its own elapsed time, so this running total drifts
    /// from theirs by rounding. Rescanning within this long and stopping short by
    /// this margin keeps that drift from hiding a root's end.
    const LONGEST_QUIET: f64 = 1.0;
    const MARGIN: f64 = 1e-6;

    fn covers(&self, epoch: u64, seconds: f64) -> bool {
        self.scanned_at == epoch && self.quiet_for > seconds + seconds * Self::MARGIN + Self::MARGIN
    }
}

impl Step {
    pub(super) fn at(self, within: f64) -> f64 {
        if self.frame_delta == 0.0 {
            0.0
        } else {
            ((self.offset + within) / self.frame_delta).clamp(0.0, 1.0)
        }
    }
}

pub(super) fn run(
    world: &mut World,
    delta: f64,
    clock: TweenClock,
    phase: TweenUpdatePhase,
) -> Result<(), TweenError> {
    traced(world, |world| run_inner(world, delta, clock, phase))
}

pub(crate) fn run_manual(world: &mut World, delta: f64) -> Result<(), TweenError> {
    traced(world, |world| {
        crate::error::validate_time(delta)?;
        maintain(world);
        super::preflight(world, delta, TweenClock::Manual, None)?;
        for phase in [
            TweenUpdatePhase::EarlyUpdate,
            TweenUpdatePhase::FixedUpdate,
            TweenUpdatePhase::Update,
            TweenUpdatePhase::LateUpdate,
        ] {
            evaluate_domain(world, delta, TweenClock::Manual, phase);
        }
        // One exclusive world borrow covers all phases; callbacks are deferred.
        // Selected roots validate at each boundary. Recheck every other root
        // after writes so paused or other-clock targets cannot remain invalid.
        maintain(world);
        Ok(())
    })
}

fn traced(
    world: &mut World,
    advance: impl FnOnce(&mut World) -> Result<(), TweenError>,
) -> Result<(), TweenError> {
    #[cfg(feature = "profiler")]
    let _scope = acacia_profiler::scope::ScopeGuard::new_static("tween_timeline");
    #[cfg(feature = "profiler")]
    let initial = super::active_count(world);
    let result = advance(world);
    #[cfg(any(feature = "measurement", feature = "profiler"))]
    if let Some(runtime) = world.get_resource::<TweenRuntime>() {
        runtime.storage.report();
    }
    #[cfg(feature = "profiler")]
    {
        let live = super::active_count(world);
        acacia_profiler::scope::counter("tween_playbacks", u64::from(live));
        acacia_profiler::scope::counter(
            "tween_retirements",
            u64::from(initial.saturating_sub(live)),
        );
    }
    result
}

fn run_inner(
    world: &mut World,
    delta: f64,
    clock: TweenClock,
    phase: TweenUpdatePhase,
) -> Result<(), TweenError> {
    crate::error::validate_time(delta)?;
    maintain(world);
    super::preflight(world, delta, clock, Some(phase))?;
    evaluate_domain(world, delta, clock, phase);
    Ok(())
}

fn evaluate_domain(world: &mut World, delta: f64, clock: TweenClock, phase: TweenUpdatePhase) {
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        {
            measure_stage!(Ordering);
            runtime
                .domain_order
                .copy(clock, phase, &mut runtime.ordered);
        }
        let domain = super::ordering::DomainOrder::domain(clock, phase);
        let mut offset = 0.0;
        loop {
            let remaining = delta - offset;
            let quiet = runtime.schedules[domain].covers(runtime.schedule_epoch, remaining);
            let boundary = if quiet {
                None
            } else {
                measure_stage!(Boundaries);
                runtime.scan_schedule(domain, clock, phase)
            };
            let capture = boundary.is_some_and(|at| at <= remaining);
            let amount = if capture {
                let at = boundary.unwrap_or(remaining);
                if at > 0.0 {
                    at.next_up().min(remaining)
                } else {
                    0.0
                }
            } else {
                remaining
            };
            let step = Step {
                delta: amount,
                offset,
                frame_delta: delta,
                clock,
                phase,
                capture,
                world_targets: runtime.schedules[domain].world_targets,
                quiet,
            };
            measure_count!(boundaries);
            runtime.step(world, step);
            runtime.schedules[domain].quiet_for -= amount;
            if amount >= remaining {
                break;
            }
            offset += amount;
        }
        runtime.flush_scheduled();
    });
}

pub(crate) fn maintain(world: &mut World) {
    measure_stage!(Maintenance);
    if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
        runtime.play_headroom = 0;
    }
    #[cfg(feature = "profiler")]
    let _scope = acacia_profiler::scope::ScopeGuard::new_static("tween_maintenance");
    super::preview::collect_abandoned(world);
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        // Admission reserves terminal and release notifications independently
        // of marker demand. Maintenance consumes those reservations even when
        // the requested timeline step cannot fit in the remaining queue.
        runtime.reap_invalid(world);
        runtime.flush_scheduled();
    });
}

impl TweenRuntime {
    /// The soonest capture among this domain's advancing roots, recording how
    /// long the domain can go without another look at them.
    fn scan_schedule(
        &mut self,
        domain: usize,
        clock: TweenClock,
        phase: TweenUpdatePhase,
    ) -> Option<f64> {
        let mut world_targets = false;
        let mut first_end = f64::INFINITY;
        let boundary = self
            .ordered
            .iter()
            .filter_map(|&id| {
                let p = self.playbacks.get(id)?;
                if !p.advances_in(clock, phase) {
                    return None;
                }
                world_targets |= p.has_world_targets;
                first_end = first_end.min((p.duration() - p.elapsed) / p.time_scale);
                if !p.started {
                    return Some(0.0);
                }
                p.next_capture_time()
                    .map(|start| ((start - p.elapsed) / p.time_scale).max(0.0))
            })
            .min_by(f64::total_cmp);
        self.schedules[domain] = DomainSchedule {
            scanned_at: self.schedule_epoch,
            quiet_for: boundary
                .unwrap_or(f64::INFINITY)
                .min(first_end)
                .min(DomainSchedule::LONGEST_QUIET),
            world_targets,
        };
        boundary
    }

    fn flush_scheduled(&mut self) {
        self.scheduled.sort_unstable_by(|a, b| {
            a.at.total_cmp(&b.at)
                .then_with(|| a.root_order.cmp(&b.root_order))
                .then_with(|| a.order.cmp(&b.order))
        });
        self.callbacks
            .extend(self.scheduled.drain(..).map(|event| event.notification));
        self.flush_endings();
    }

    // Validate every domain before selecting advancing roots. Paused and delayed
    // targets remain promptly reaped, including when another domain is stepped.
    fn reap_invalid(&mut self, world: &mut World) {
        let epoch = world.structural_epoch();
        let field_epoch = self.field_epoch;
        // Only a lease can interrupt a root, so only observed roots need asking.
        let (playbacks, retiring) = (&self.playbacks, &mut self.retiring);
        self.observed.retain(|&id| {
            let Some(lease) = playbacks.get(id).and_then(|p| p.lease.as_ref()) else {
                return false;
            };
            if let Some(outcome) = lease.interruption() {
                retiring.push((id, outcome, 0.));
            }
            true
        });
        // Every root passed its check at these epochs, and would again.
        if self.unguarded_roots != 0 || self.reaped_at != Some((epoch, field_epoch)) {
            for (id, playback) in self.playbacks.iter_mut() {
                measure_count!(maintenance_roots);
                if playback.interruption().is_some() {
                    continue;
                }
                if let Err(outcome) = playback.validate_at_epoch(world, epoch, field_epoch) {
                    self.retiring.push((id, outcome, 0.));
                }
            }
            self.reaped_at = Some((epoch, field_epoch));
        }
        self.flush_retirements(world);
    }

    fn step(&mut self, world: &mut World, step: Step) {
        let world_targets = step.world_targets;
        self.step_sequence = self.step_sequence.wrapping_add(1);
        // Writers retiring during this step still wrote during it, so what they
        // may have broken gets checked after it too.
        let fields_written = self.live_field_writers != 0;
        self.note_field_writes(fields_written);
        let ending = !step.quiet
            && self.ordered.iter().any(|&id| {
                self.playbacks.get(id).is_some_and(|p| {
                    p.advances_in(step.clock, step.phase)
                        && p.elapsed + step.delta * p.time_scale >= p.duration()
                })
            });
        // A sole local root already determines the final write order. Stage the
        // exact capture instant once, then reuse it for the first leaf capture.
        let single_local = !world_targets && self.ordered.len() == 1;
        let staged_capture = if single_local && step.capture {
            self.playbacks.get(self.ordered[0]).and_then(|p| {
                p.next_capture_time()
                    .filter(|&at| at <= p.elapsed + step.delta * p.time_scale)
            })
        } else {
            None
        };
        if step.capture || world_targets || ending {
            self.stage_writes(
                world,
                step.delta,
                step.clock,
                step.phase,
                step.at(0.0),
                staged_capture,
            );
            self.flush_retirements(world);
        }
        // The old endpoints are already written. Completed ownership ends at
        // this boundary before incoming children claim overlapping fields. New
        // zero-duration children at the endpoint still activate in authored order.
        if ending {
            for (_, playback) in self.playbacks.iter_mut() {
                if playback.advances_in(step.clock, step.phase)
                    && playback.elapsed + step.delta * playback.time_scale >= playback.duration()
                {
                    self.ownership.release(playback);
                    playback.end_ownership();
                }
            }
        }

        for i in 0..self.ordered.len() {
            measure_count!(visited_roots);
            let id = self.ordered[i];
            let epoch = world.structural_epoch();
            let field_epoch = self.field_epoch;
            let Some(mut playback) = self.playbacks.get_mut(id) else {
                continue;
            };
            if let Some(outcome) = playback
                .interruption()
                .or_else(|| playback.validate_at_epoch(world, epoch, field_epoch).err())
            {
                self.retire_scheduled(world, id, outcome, step.at(0.0));
                continue;
            }
            // Past its activations, an unobserved root has nothing to claim.
            let claims = playback.pending_activations != 0 || playback.lease.is_some();
            if claims && playback.advances_in(step.clock, step.phase) {
                let through =
                    (playback.elapsed + step.delta * playback.time_scale).min(playback.duration());
                if !self.claim(world, id, through, Some(step)) {
                    continue;
                }
                let Some(claimed) = self.playbacks.get_mut(id) else {
                    continue;
                };
                playback = claimed;
            }
            if playback.has_end_candidates {
                self.final_writes(id);
                let Some(written) = self.playbacks.get_mut(id) else {
                    continue;
                };
                playback = written;
            }
            let mut retirement_at = step.at(0.0);
            let outcome = if let Some(outcome) = playback.interruption() {
                Some(outcome)
            } else if !playback.advances_in(step.clock, step.phase) {
                None
            } else {
                let previous = playback.elapsed;
                let callback_end = (previous + step.delta * playback.time_scale).min(f64::MAX);
                let next = callback_end.min(playback.duration());
                let first = !playback.started;
                measure_stage!(Evaluation);
                match playback.evaluate_staged(
                    world,
                    &mut self.outputs,
                    next,
                    false,
                    staged_capture,
                ) {
                    Ok(completed) => {
                        if completed {
                            let within = ((playback.duration() - previous) / playback.time_scale)
                                .clamp(0.0, step.delta);
                            retirement_at = step.at(within);
                        }
                        if playback.has_callbacks {
                            let start = self.scheduled.len();
                            playback.collect_callbacks(
                                previous,
                                callback_end,
                                first,
                                &mut self.scheduled,
                            );
                            for event in &mut self.scheduled[start..] {
                                event.at = step.at(event.at * step.delta);
                            }
                        }
                        completed.then_some(TweenOutcome::Completed)
                    }
                    Err(outcome) => Some(outcome),
                }
            };
            playback.last_step = self.step_sequence;
            if let Some(outcome) = outcome {
                if outcome == TweenOutcome::Completed {
                    self.ownership.release(playback);
                    playback.end_ownership();
                    self.retiring.push((id, outcome, retirement_at));
                } else {
                    self.retire_scheduled(world, id, outcome, retirement_at);
                }
            }
        }
        if world_targets || (!single_local && (step.capture || ending)) {
            for i in 0..self.ordered.len() {
                self.final_writes(self.ordered[i]);
            }
            self.stage_writes(
                world,
                0.0,
                step.clock,
                step.phase,
                step.at(step.delta),
                None,
            );
        }
        self.flush_retirements(world);
        self.note_field_writes(fields_written);
    }

    #[inline]
    pub(super) fn note_field_writes(&mut self, written: bool) {
        self.field_epoch = self.field_epoch.wrapping_add(u64::from(written));
    }
}
