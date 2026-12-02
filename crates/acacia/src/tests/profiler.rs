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
