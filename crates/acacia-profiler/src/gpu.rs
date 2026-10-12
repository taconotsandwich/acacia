use crate::GpuPassTiming;

/// Completed GPU timings retain the frame that recorded their commands.
#[derive(Debug, Clone)]
pub struct GpuFrameTimings {
    pub frame_number: u64,
    pub passes: Vec<GpuPassTiming>,
}

/// Calculate a forward tick distance, accounting only for a reported counter
/// width. A backwards counter of unknown width cannot be interpreted safely.
pub fn timestamp_delta(begin: u64, end: u64, valid_bits: Option<u32>) -> Option<u64> {
    match valid_bits {
        Some(bits @ 1..=64) => {
            let mask = u64::MAX >> (64 - bits);
            let delta = end.wrapping_sub(begin) & mask;
            // A half-range or longer sample cannot distinguish a wrap from an
            // out-of-order or reset counter. Drop it instead of inventing time.
            (delta <= mask / 2).then_some(delta)
        }
        None => end.checked_sub(begin),
        Some(_) => None,
    }
}

impl GpuFrameTimings {
    pub fn from_timestamps(
        frame_number: u64,
        labels: &[String],
        timestamps: &[u64],
        valid_bits: Option<u32>,
        period_ns: f32,
    ) -> Option<Self> {
        if timestamps.len() != labels.len().checked_mul(2)?
            || !period_ns.is_finite()
            || period_ns <= 0.0
        {
            return None;
        }
        let passes = labels
            .iter()
            .zip(timestamps.as_chunks::<2>().0)
            .map(|(name, &[begin, end])| {
                Some(GpuPassTiming {
                    name: name.clone(),
                    duration_us: timestamp_delta(begin, end, valid_bits)? as f64
                        * f64::from(period_ns)
                        / 1000.0,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            frame_number,
            passes,
        })
    }
}

#[cfg(test)]
#[path = "tests/gpu/mod.rs"]
mod tests;
