/// A cycle sample is right-continuous at repeating boundaries. The terminal
/// sample belongs to the last leg at progress one, rather than a new leg.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CycleSample {
    pub leg: u64,
    pub completed_legs: u64,
    pub progress: f32,
    pub completed: bool,
}

#[inline(always)]
pub(crate) fn sample_cycles(elapsed: f64, duration: f64, legs: Option<u64>) -> CycleSample {
    if let Some(legs) = legs {
        if duration == 0.0 || elapsed >= total_of_legs(duration, legs) {
            return CycleSample {
                leg: legs - 1,
                completed_legs: legs,
                progress: 1.0,
                completed: true,
            };
        }
    }
    let crossed = crossed_cycles(elapsed, duration);
    CycleSample {
        leg: crossed,
        completed_legs: crossed,
        progress: (remainder(elapsed, duration) / duration) as f32,
        completed: false,
    }
}

/// How long this many legs take. Nearly every tween has one, and converting a
/// `u64` to a float is many instructions on the baseline instruction set.
#[inline(always)]
fn total_of_legs(duration: f64, legs: u64) -> f64 {
    if legs == 1 {
        duration
    } else {
        duration * legs as f64
    }
}

/// The leg `sample_cycles` would report, without computing its progress.
#[inline]
pub(crate) fn cycle_leg(elapsed: f64, duration: f64, legs: Option<u64>) -> u64 {
    if let Some(legs) = legs {
        if duration == 0.0 || elapsed >= total_of_legs(duration, legs) {
            return legs - 1;
        }
    }
    crossed_cycles(elapsed, duration)
}

/// Whole cycles in `elapsed`, without dividing inside the first, where nearly every
/// tween spends its life. Casting saturates negatives to zero, as a floor would.
#[inline(always)]
fn crossed_cycles(elapsed: f64, duration: f64) -> u64 {
    if elapsed < duration {
        0
    } else {
        cycles_past_first(elapsed, duration)
    }
}

/// Apart for the same reason as `remainder_past_first_cycle`.
#[cold]
#[inline(never)]
fn cycles_past_first(elapsed: f64, duration: f64) -> u64 {
    (elapsed / duration) as u64
}

/// `elapsed % duration`, skipping the library call inside the first cycle,
/// where the remainder is exactly `elapsed`.
#[inline]
pub(crate) fn remainder(elapsed: f64, duration: f64) -> f64 {
    if (0.0..duration).contains(&elapsed) {
        elapsed
    } else {
        remainder_past_first_cycle(elapsed, duration)
    }
}

/// Apart so the compiler cannot make this call unconditional. It counts a float
/// remainder as free of side effects and would compute it on both branches.
#[cold]
#[inline(never)]
fn remainder_past_first_cycle(elapsed: f64, duration: f64) -> f64 {
    elapsed % duration
}
