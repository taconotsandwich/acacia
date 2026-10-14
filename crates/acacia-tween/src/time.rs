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
    let crossed = (elapsed / duration).floor();
    CycleSample {
        leg: crossed as u64,
        completed_legs: crossed as u64,
        progress: ((elapsed % duration) / duration) as f32,
        completed: false,
    }
}
