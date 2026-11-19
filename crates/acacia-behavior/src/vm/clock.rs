use crate::{BehaviorClock, ExecutionPhase, PausePolicy};

use super::{BehaviorVm, VmError, VmYield};

/// Who may advance an execution, how often it evaluates, and the time it has not evaluated yet.
#[derive(Clone, Debug)]
pub(super) struct ClockState {
    clock: BehaviorClock,
    tick_interval: u32,
    tick_phase: u32,
    pause_policy: PausePolicy,
    last_step: Option<u64>,
    rejected_ticks: u32,
    pub(super) pending_delta: f32,
    pub(super) evaluation_delta: f32,
}

impl Default for ClockState {
    fn default() -> Self {
        Self {
            clock: BehaviorClock::Manual,
            tick_interval: 1,
            tick_phase: 0,
            pause_policy: PausePolicy::Freeze,
            last_step: None,
            rejected_ticks: 0,
            pending_delta: 0.0,
            evaluation_delta: 0.0,
        }
    }
}

impl BehaviorVm {
    pub fn clock(&self) -> BehaviorClock {
        self.clock.clock
    }

    pub fn tick_interval(&self) -> u32 {
        self.clock.tick_interval
    }

    pub fn tick_phase(&self) -> u32 {
        self.clock.tick_phase
    }

    pub fn pause_policy(&self) -> PausePolicy {
        self.clock.pause_policy
    }

    /// Ticks refused because another source owns the clock or the step already advanced.
    pub fn rejected_ticks(&self) -> u32 {
        self.clock.rejected_ticks
    }

    /// The time the running evaluation covers, including steps a lower tick rate skipped. Zero
    /// outside an evaluation.
    pub fn evaluation_delta(&self) -> f32 {
        self.clock.evaluation_delta
    }

    /// Assigns the clock that owns this execution. The configuration survives restarts and graph
    /// replacement. A manual clock always evaluates when ticked, so it has no tick rate. Steps and
    /// banked time belong to one clock, so only changing the clock clears them.
    pub fn configure_clock(
        &mut self,
        clock: BehaviorClock,
        tick_interval: u32,
        tick_phase: u32,
        pause_policy: PausePolicy,
    ) -> Result<(), VmError> {
        self.require_idle()?;
        if tick_interval == 0
            || tick_phase >= tick_interval
            || (clock == BehaviorClock::Manual && tick_interval != 1)
        {
            return Err(VmError::InvalidTickRate {
                clock,
                tick_interval,
                tick_phase,
            });
        }
        if clock != self.clock.clock {
            self.clock.last_step = None;
            self.clock.pending_delta = 0.0;
        }
        self.clock.clock = clock;
        self.clock.tick_interval = tick_interval;
        self.clock.tick_phase = tick_phase;
        self.clock.pause_policy = pause_policy;
        Ok(())
    }

    /// Advances an execution the caller owns. Every call evaluates, so a caller can substep.
    pub fn begin_tick(&mut self, delta_time: f32) -> Result<VmYield, VmError> {
        self.require_idle()?;
        require_delta_time(delta_time)?;
        if self.clock.clock != BehaviorClock::Manual {
            return Err(self.reject(VmError::WrongClock {
                owner: self.clock.clock,
                ticked_by: BehaviorClock::Manual,
            }));
        }
        self.advance(delta_time, true)
    }

    /// Advances an execution from an automatic clock. `step` is that clock's own counter: each
    /// value advances the execution at most once, and a step the tick rate skips only banks its
    /// time for the next evaluation.
    pub fn begin_step(
        &mut self,
        ticked_by: BehaviorClock,
        step: u64,
        delta_time: f32,
    ) -> Result<VmYield, VmError> {
        self.require_idle()?;
        require_delta_time(delta_time)?;
        if ticked_by != self.clock.clock || ticked_by == BehaviorClock::Manual {
            return Err(self.reject(VmError::WrongClock {
                owner: self.clock.clock,
                ticked_by,
            }));
        }
        if self.clock.last_step.is_some_and(|last| step <= last) {
            return Err(self.reject(VmError::AlreadyStepped { step }));
        }
        self.clock.last_step = Some(step);
        let phased = step.wrapping_add(u64::from(self.clock.tick_phase));
        self.advance(
            delta_time,
            phased % u64::from(self.clock.tick_interval) == 0,
        )
    }

    fn advance(&mut self, delta_time: f32, due: bool) -> Result<VmYield, VmError> {
        match self.phase {
            ExecutionPhase::Stopped => return Err(VmError::NotActive),
            ExecutionPhase::Finished => return Ok(VmYield::Complete(self.status())),
            ExecutionPhase::Active => {}
        }
        if self.paused {
            if self.clock.pause_policy == PausePolicy::CatchUp {
                self.clock.pending_delta += delta_time;
            }
            return Ok(VmYield::Complete(self.status()));
        }
        self.clock.pending_delta += delta_time;
        if !due {
            return Ok(VmYield::Complete(self.status()));
        }
        let delta_time = std::mem::take(&mut self.clock.pending_delta);
        self.begin_evaluation(delta_time)
    }

    fn reject(&mut self, error: VmError) -> VmError {
        self.clock.rejected_ticks = self.clock.rejected_ticks.saturating_add(1);
        error
    }
}

fn require_delta_time(delta_time: f32) -> Result<(), VmError> {
    if delta_time.is_finite() && delta_time >= 0.0 {
        Ok(())
    } else {
        Err(VmError::InvalidDeltaTime)
    }
}
