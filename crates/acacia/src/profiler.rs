//! Gameplay profiling scopes, counters, and gauges.

/// Zero-sized facade for emitting profiling scopes, counters, and gauges.
pub struct Profiler;

impl Profiler {
    /// Begin a named profiling scope on the calling thread.
    pub fn begin_scope(name: &str) {
        #[cfg(feature = "profiler")]
        if !name.trim().is_empty() {
            acacia_profiler::begin(name);
        }
        #[cfg(not(feature = "profiler"))]
        let _ = name;
    }

    /// End the most recent profiling scope on the calling thread.
    pub fn end_scope() {
        #[cfg(feature = "profiler")]
        acacia_profiler::end();
    }

    /// Add a signed delta to a named profiling counter for the current frame.
    pub fn counter(name: &str, delta: i64) {
        if name.trim().is_empty() {
            return;
        }
        #[cfg(feature = "profiler")]
        acacia_profiler::counter(name, delta);
        #[cfg(not(feature = "profiler"))]
        let _ = delta;
    }

    /// Record a finite floating-point gauge sample for the current frame.
    pub fn gauge(name: &str, value: f64) {
        if name.trim().is_empty() {
            return;
        }
        #[cfg(feature = "profiler")]
        acacia_profiler::gauge(name, value);
        #[cfg(not(feature = "profiler"))]
        let _ = value;
    }

    /// Open a named profiling scope that ends automatically when dropped.
    #[must_use]
    pub fn scope(name: &str) -> ProfilerScope {
        ProfilerScope::new(name)
    }
}

/// RAII scope guard that ends its profiling scope when dropped.
pub struct ProfilerScope {
    active: bool,
}

impl ProfilerScope {
    /// Begin a named profiling scope that ends when this guard drops.
    #[must_use]
    pub fn new(name: &str) -> Self {
        if name.trim().is_empty() {
            return Self { active: false };
        }
        Profiler::begin_scope(name);
        Self { active: true }
    }
}

impl Drop for ProfilerScope {
    fn drop(&mut self) {
        if self.active {
            Profiler::end_scope();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stripped_or_blank_calls_do_not_panic() {
        Profiler::begin_scope("");
        Profiler::end_scope();
        Profiler::counter("calls", 3);
        Profiler::gauge("fps", 60.0);
        drop(ProfilerScope::new(" "));
        drop(Profiler::scope("test"));
    }

    #[cfg(feature = "profiler")]
    #[test]
    fn profiler_feature_records_metrics() {
        let prev = acacia_profiler::scope::is_enabled();
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(true);
        {
            let _scope = Profiler::scope("facade_scope");
            Profiler::counter("facade_counter", 4);
            Profiler::gauge("facade_gauge", 99.5);
        }
        let samples = acacia_profiler::scope::take_thread_samples();
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(prev);

        assert!(samples.spans.iter().any(|s| s.name == "facade_scope"));
        assert!(
            samples
                .counters
                .iter()
                .any(|c| c.name == "facade_counter" && c.value == 4)
        );
        assert!(
            samples
                .gauges
                .iter()
                .any(|g| g.name == "facade_gauge" && g.value == 99.5)
        );
    }
}
