
use super::*;

#[test]
fn profiler_is_opt_in_by_default() {
    assert!(!ProfilerConfig::default().enabled);
}
