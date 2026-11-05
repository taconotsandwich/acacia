/// A cycle sample is right-continuous at repeating boundaries. The terminal
/// sample belongs to the last leg at progress one, rather than a new leg.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CycleSample {
    pub leg: u64,
    pub completed_legs: u64,
    pub progress: f32,
    pub completed: bool,
}

pub(crate) fn sample_cycles(elapsed: f64, duration: f64, legs: Option<u64>) -> CycleSample {
    if let Some(legs) = legs {
        if duration == 0.0 || elapsed >= duration * legs as f64 {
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

/// The leg `sample_cycles` would report, without computing its progress.
#[inline]
pub(crate) fn cycle_leg(elapsed: f64, duration: f64, legs: Option<u64>) -> u64 {
    if let Some(legs) = legs {
        if duration == 0.0 || elapsed >= duration * legs as f64 {
            return legs - 1;
        }
    }
    crossed_cycles(elapsed, duration)
}

/// Whole cycles in `elapsed`, without dividing inside the first, where nearly every
/// tween spends its life. Casting saturates negatives to zero, as a floor would.
#[inline]
fn crossed_cycles(elapsed: f64, duration: f64) -> u64 {
    if elapsed < duration {
        0
    } else {
        (elapsed / duration) as u64
    }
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
