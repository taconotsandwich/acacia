use super::*;

#[cfg(feature = "profiler")]
struct EnabledGuard(bool);

#[cfg(feature = "profiler")]
impl EnabledGuard {
    fn enable() -> Self {
        let prev = acacia_profiler::scope::is_enabled();
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(true);
        Self(prev)
    }
}

#[cfg(feature = "profiler")]
impl Drop for EnabledGuard {
    fn drop(&mut self) {
        acacia_profiler::scope::reset_thread_state();
        acacia_profiler::scope::set_enabled(self.0);
    }
}

#[test]
fn empty_scope_or_metric_does_not_panic() {
    Profiler::begin_scope("");
    Profiler::begin_scope("   ");
    Profiler::end_scope();
    Profiler::counter(" ", 1);
    Profiler::gauge("", 1.0);
    drop(ProfilerScope::new(""));
    drop(Profiler::scope("my_scope"));
}

#[cfg(feature = "profiler")]
#[test]
fn profiler_records_when_feature_enabled() {
    let _guard = EnabledGuard::enable();
    {
        let _scope = Profiler::scope("script_rs_scope");
        Profiler::counter("script_rs_counter", 7);
        Profiler::gauge("script_rs_gauge", 3.5);
    }
    let samples = acacia_profiler::scope::take_thread_samples();
    assert!(samples.spans.iter().any(|s| s.name == "script_rs_scope"));
    assert!(
        samples
            .counters
            .iter()
            .any(|c| c.name == "script_rs_counter" && c.value == 7)
    );
    assert!(
        samples
            .gauges
            .iter()
            .any(|g| g.name == "script_rs_gauge" && g.value == 3.5)
    );
}
