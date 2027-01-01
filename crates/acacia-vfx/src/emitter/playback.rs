use acacia_core::Vector4;

use crate::compiled::values::EvalContext;
use crate::compiled::{CompiledBurst, CompiledEffect};
use crate::random::{ParticleRandom, channel, event_seed};

use super::ParticleSystemState;

// ---------------------------------------------------------------------------
// Playback: the emitter lifecycle and its per-step spawn plan
// ---------------------------------------------------------------------------

/// Whether an emitter's timeline advances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RunState {
    /// Not playing; nothing simulates or draws.
    #[default]
    Stopped,
    /// Playing: emitting until the effect's duration ends or the emitter is
    /// stopped gracefully, then finishing while the remaining particles live
    /// out their lifetimes.
    Running,
    /// Frozen with its particles kept.
    Paused,
}

/// Particles one spawn source releases in a step. Every particle in a batch
/// evaluates its start values at the same emission-cycle progress `x`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpawnBatch {
    pub count: u32,
    pub x: f32,
}

/// What a step's plan depends on besides the effect.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlanInputs<'a> {
    /// The emitter's 32-bit seed.
    pub seed: u32,
    /// Resolved parameter values.
    pub parameters: &'a [Vector4],
    /// Seconds simulated this step.
    pub dt: f32,
    /// Distance level-of-detail scale for the rates.
    pub lod_scale: f32,
    /// How far the emitter moved this step (rate over distance).
    pub moved: f32,
    /// Particles queued by `emit`.
    pub pending: u32,
}

/// Bursts that fire more often than this in one step are clamped (a
/// near-zero interval would otherwise loop for a very long time).
const MAX_BURST_FIRES_PER_STEP: u32 = 4096;
/// Emission cycles one step may cross (a tiny duration with a large step).
const MAX_CYCLES_PER_STEP: u32 = 64;

/// The emitter's position on its timeline.
#[derive(Debug, Clone, Default)]
pub(crate) struct Playback {
    pub run: RunState,
    /// Whether the emission timeline still releases particles. Cleared when
    /// a non-looping effect reaches the end of its duration.
    pub emitting: bool,
    /// Set by `play` from stopped; the next step draws the start delay and
    /// prewarms, which need the effect.
    pub start_pending: bool,
    /// Start delay left before the timeline begins.
    delay: f32,
    /// Seconds simulated since playback started (start delay included).
    pub time: f32,
    /// Completed emission cycles.
    cycle: u32,
    /// Seconds into the current cycle.
    cycle_time: f32,
    rate_carry: f32,
    distance_carry: f32,
    /// Steps planned; keys each step's rate draw.
    steps: u32,
    /// Times playback started; keys each start-delay draw.
    plays: u32,
    /// Particles spawned since playback started; the next particle's seed
    /// index.
    pub spawned: u32,
}

impl Playback {
    /// A playback that starts running (`auto_play`) or stays stopped.
    pub(crate) fn new(auto_play: bool) -> Self {
        let mut playback = Self::default();
        if auto_play {
            playback.play();
        }
        playback
    }

    /// Start (from stopped), resume (from paused), or emit again (while
    /// finishing; the live particles stay).
    pub(crate) fn play(&mut self) {
        match self.run {
            RunState::Running if self.emitting || self.start_pending => {}
            RunState::Running => {
                // Finishing: a new play of the timeline. The spawn index keeps
                // counting so new particles do not repeat the live ones' seeds.
                let (plays, spawned) = (self.plays.wrapping_add(1), self.spawned);
                *self = Self {
                    run: RunState::Running,
                    emitting: true,
                    start_pending: true,
                    plays,
                    spawned,
                    ..Self::default()
                };
            }
            RunState::Paused => self.run = RunState::Running,
            RunState::Stopped => {
                let plays = self.plays.wrapping_add(1);
                *self = Self {
                    run: RunState::Running,
                    emitting: true,
                    start_pending: true,
                    plays,
                    ..Self::default()
                };
            }
        }
    }

    /// Run a stopped emitter without its own emission, so queued emits spawn
    /// and the emitter finishes once they die. Does nothing otherwise.
    pub(crate) fn run_without_emission(&mut self) {
        if self.run == RunState::Stopped {
            *self = Self {
                run: RunState::Running,
                plays: self.plays,
                ..Self::default()
            };
        }
    }

    /// Stop releasing particles; the live ones finish their lifetimes. A
    /// paused emitter stays paused.
    pub(crate) fn stop_emitting(&mut self) {
        self.emitting = false;
        self.start_pending = false;
        self.delay = 0.0;
    }

    /// Freeze a running emitter.
    pub(crate) fn pause(&mut self) {
        if self.run == RunState::Running {
            self.run = RunState::Paused;
        }
    }

    /// Stop the timeline at once.
    pub(crate) fn stop(&mut self) {
        self.run = RunState::Stopped;
        self.emitting = false;
        self.start_pending = false;
    }

    /// The public playback state.
    pub(crate) fn state(&self) -> ParticleSystemState {
        match self.run {
            RunState::Stopped => ParticleSystemState::Stopped,
            RunState::Running if self.emitting || self.start_pending => ParticleSystemState::Playing,
            RunState::Running => ParticleSystemState::Finishing,
            RunState::Paused => ParticleSystemState::Paused,
        }
    }

    /// Emission-cycle progress now.
    pub(crate) fn progress(&self, effect: &CompiledEffect) -> f32 {
        effect.cycle_progress(self.cycle_time)
    }

    /// Draw this play's start delay. Returns whether the effect asks for a
    /// prewarm.
    pub(crate) fn begin(&mut self, effect: &CompiledEffect, seed: u32, parameters: &[Vector4]) -> bool {
        self.start_pending = false;
        let ctx = EvalContext {
            luts: &effect.luts,
            parameters,
        };
        let random = ParticleRandom::new(event_seed(seed, channel::START_DELAY, self.plays));
        let delay = effect.lifecycle.start_delay.eval(0.0, random, 0, ctx);
        self.delay = if delay.is_finite() { delay.max(0.0) } else { 0.0 };
        effect.lifecycle.prewarm
    }

    /// Advance the timeline by `inputs.dt` and list what spawns this step.
    pub(crate) fn plan(&mut self, effect: &CompiledEffect, inputs: PlanInputs<'_>, out: &mut Vec<SpawnBatch>) {
        out.clear();
        self.steps = self.steps.wrapping_add(1);
        self.time += inputs.dt;
        let mut remaining = inputs.dt;
        if self.delay > 0.0 {
            let used = self.delay.min(remaining);
            self.delay -= used;
            remaining -= used;
        }
        let ctx = EvalContext {
            luts: &effect.luts,
            parameters: inputs.parameters,
        };
        let length = effect.lifecycle.duration;
        let mut cycles = 0;
        while self.emitting && remaining > 0.0 && cycles < MAX_CYCLES_PER_STEP {
            cycles += 1;
            let start = self.cycle_time;
            // The span is taken from `remaining` directly (not `end - start`),
            // so a whole-number `rate * dt` stays whole however far into the
            // cycle the step lands.
            let left = length.map(|length| (length - start).max(0.0));
            let span = left.map_or(remaining, |left| remaining.min(left));
            let end = start + span;
            let x = effect.cycle_progress(start);
            let random = ParticleRandom::new(event_seed(inputs.seed, channel::RATE, self.steps));
            let rate = finite_rate(effect.rate_over_time.eval(x, random, 0, ctx));
            self.rate_carry += rate * span * inputs.lod_scale;
            push_whole(&mut self.rate_carry, x, out);
            for (index, burst) in effect.bursts.iter().enumerate() {
                self.fire_burst(effect, index, burst, (start, end), inputs.seed, ctx, out);
            }
            remaining -= span;
            match (length, left) {
                (Some(length), Some(left)) if span >= left => {
                    if effect.lifecycle.looping {
                        self.cycle = self.cycle.wrapping_add(1);
                        self.cycle_time = 0.0;
                    } else {
                        self.cycle_time = length;
                        self.emitting = false;
                    }
                }
                _ => self.cycle_time = end,
            }
        }
        let x = self.progress(effect);
        if self.emitting && self.delay <= 0.0 && inputs.moved > 0.0 {
            let random = ParticleRandom::new(event_seed(inputs.seed, channel::RATE + 1, self.steps));
            let rate = finite_rate(effect.rate_over_distance.eval(x, random, 0, ctx));
            self.distance_carry += rate * inputs.moved * inputs.lod_scale;
            push_whole(&mut self.distance_carry, x, out);
        }
        if inputs.pending > 0 {
            out.push(SpawnBatch {
                count: inputs.pending,
                x,
            });
        }
    }

    /// Release every fire of `burst` whose time falls in the cycle-time
    /// window `[start, end)`.
    #[allow(clippy::too_many_arguments)]
    fn fire_burst(
        &self,
        effect: &CompiledEffect,
        index: usize,
        burst: &CompiledBurst,
        (start, end): (f32, f32),
        seed: u32,
        ctx: EvalContext<'_>,
        out: &mut Vec<SpawnBatch>,
    ) {
        let first = if burst.interval > 0.0 && start > burst.time {
            ((start - burst.time) / burst.interval).floor() as u32
        } else {
            0
        };
        let key = channel::BURST.wrapping_add(index as u32 * 2);
        for fire in first..first.saturating_add(MAX_BURST_FIRES_PER_STEP) {
            if (burst.cycles != 0 && fire >= burst.cycles) || (burst.interval <= 0.0 && fire > 0) {
                break;
            }
            let time = burst.time + burst.interval * fire as f32;
            if time >= end || effect.lifecycle.duration.is_some_and(|length| time >= length) {
                break;
            }
            if time >= start {
                let counter = self.cycle.wrapping_shl(16) ^ fire;
                let roll = ParticleRandom::new(event_seed(seed, key, counter)).unit(0);
                if roll < burst.probability {
                    let x = effect.cycle_progress(time);
                    let random = ParticleRandom::new(event_seed(seed, key + 1, counter));
                    let count = finite_rate(burst.count.eval(x, random, 0, ctx)).round();
                    if count >= 1.0 {
                        out.push(SpawnBatch {
                            count: count.min(u32::MAX as f32) as u32,
                            x,
                        });
                    }
                }
            }
        }
    }
}

/// A rate or count that cannot be negative or non-finite.
fn finite_rate(value: f32) -> f32 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

/// Move the whole part of `carry` into a batch, keeping the fraction.
fn push_whole(carry: &mut f32, x: f32, out: &mut Vec<SpawnBatch>) {
    if !carry.is_finite() {
        *carry = 0.0;
    }
    if *carry < 1.0 {
        return;
    }
    let whole = carry.floor();
    *carry -= whole;
    out.push(SpawnBatch {
        count: whole.min(u32::MAX as f32) as u32,
        x,
    });
}
