use std::time::{Duration, Instant};

/// Records elapsed time only when the prepared benchmark runner opts in.
/// Ordinary correctness checks neither read a clock nor publish a sample.
pub struct MeasurementTimer(Option<Instant>);

impl MeasurementTimer {
    pub fn checkpoint() -> Option<Instant> {
        std::env::var_os("ACACIA_BENCH_RUN").map(|_| Instant::now())
    }

    pub fn finish_checkpoint(self, end: Option<Instant>, case: &str) {
        if let Some(end) = end {
            self.finish_at(end, case);
        }
    }

    pub fn start() -> Self {
        Self(std::env::var_os("ACACIA_BENCH_RUN").map(|_| Instant::now()))
    }

    pub fn since(start: Instant) -> Self {
        Self(std::env::var_os("ACACIA_BENCH_RUN").map(|_| start))
    }

    pub fn finish(self, case: &str) {
        if let Some(start) = self.0 {
            Self::record(case, start.elapsed());
        }
    }

    pub fn finish_at(self, end: Instant, case: &str) {
        if let Some(start) = self.0 {
            Self::record(case, end.saturating_duration_since(start));
        }
    }

    fn record(case: &str, elapsed: Duration) {
        crate::set_case(case);
        crate::record_measurement("nanoseconds", elapsed.as_secs_f64() * 1e9);
    }
}
