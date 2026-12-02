//! Gameplay profiling scopes, counters, and gauges.

/// Zero-sized facade for emitting profiling scopes, counters, and gauges.
pub struct Profiler;

impl Profiler {
    /// Begin a named profiling scope on the calling thread.
    pub fn begin_scope(name: &str) {
        #[cfg(not(any(feature = "plugin", feature = "profiler")))]
        let _ = name;
        #[cfg(any(feature = "plugin", feature = "profiler"))]
        if !name.trim().is_empty() {
            #[cfg(all(feature = "plugin", not(feature = "profiler")))]
            let _ = acacia_dylib::profiler::begin_scope(name);
            #[cfg(all(feature = "plugin", feature = "profiler"))]
            if !acacia_dylib::profiler::begin_scope(name) {
                acacia_profiler::begin(name);
            }
            #[cfg(all(not(feature = "plugin"), feature = "profiler"))]
            acacia_profiler::begin(name);
        }
    }

    /// End the most recent profiling scope on the calling thread.
    pub fn end_scope() {
        #[cfg(all(feature = "plugin", not(feature = "profiler")))]
        let _ = acacia_dylib::profiler::end_scope();
        #[cfg(all(feature = "plugin", feature = "profiler"))]
        if !acacia_dylib::profiler::end_scope() {
            acacia_profiler::end();
        }
        #[cfg(all(not(feature = "plugin"), feature = "profiler"))]
        acacia_profiler::end();
    }

    /// Add a signed delta to a named profiling counter for the current frame.
    pub fn counter(name: &str, delta: i64) {
        if name.trim().is_empty() {
            return;
        }
        #[cfg(all(feature = "plugin", not(feature = "profiler")))]
        let _ = acacia_dylib::profiler::counter(name, delta);
        #[cfg(all(feature = "plugin", feature = "profiler"))]
        if !acacia_dylib::profiler::counter(name, delta) {
            acacia_profiler::counter(name, delta);
        }
        #[cfg(all(not(feature = "plugin"), feature = "profiler"))]
        acacia_profiler::counter(name, delta);
        #[cfg(not(any(feature = "plugin", feature = "profiler")))]
        let _ = delta;
    }

    /// Record a finite floating-point gauge sample for the current frame.
    pub fn gauge(name: &str, value: f64) {
        if name.trim().is_empty() {
            return;
        }
        #[cfg(all(feature = "plugin", not(feature = "profiler")))]
        let _ = acacia_dylib::profiler::gauge(name, value);
        #[cfg(all(feature = "plugin", feature = "profiler"))]
        if !acacia_dylib::profiler::gauge(name, value) {
            acacia_profiler::gauge(name, value);
        }
        #[cfg(all(not(feature = "plugin"), feature = "profiler"))]
        acacia_profiler::gauge(name, value);
        #[cfg(not(any(feature = "plugin", feature = "profiler")))]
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
#[path = "tests/profiler.rs"]
mod tests;
