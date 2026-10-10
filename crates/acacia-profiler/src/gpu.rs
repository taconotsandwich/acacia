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
mod tests {
    use super::*;

    #[test]
    fn reported_width_wraps_but_unknown_width_does_not_guess() {
        assert_eq!(timestamp_delta(250, 5, Some(8)), Some(11));
        assert_eq!(timestamp_delta(250, 5, None), None);
        assert_eq!(timestamp_delta(10, 9, Some(8)), None);
        assert_eq!(timestamp_delta(u64::MAX - 2, 2, Some(64)), Some(5));
        assert_eq!(timestamp_delta(0, 0, Some(0)), None);
        assert_eq!(timestamp_delta(0, 0, Some(65)), None);
    }

    #[test]
    fn delayed_results_keep_frame_identity_and_exact_query_count() {
        let labels = vec!["lighting".into(), "post".into()];
        let frame =
            GpuFrameTimings::from_timestamps(42, &labels, &[10, 30, 31, 41], None, 2.0).unwrap();
        assert_eq!(frame.frame_number, 42);
        assert_eq!(frame.passes[0].name, "lighting");
        assert_eq!(frame.passes[0].duration_us, 0.04);
        assert_eq!(frame.passes[1].duration_us, 0.02);
        assert!(GpuFrameTimings::from_timestamps(42, &labels, &[10, 30], None, 2.0).is_none());
        assert!(GpuFrameTimings::from_timestamps(42, &labels, &[0; 4], None, 0.0).is_none());
    }
}
