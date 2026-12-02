use super::*;

#[test]
fn profiler_is_opt_in_by_default() {
    let config = ProfilerConfig::default();
    assert!(!config.enabled);
    assert_eq!(config.detail_level, ProfilerDetailLevel::Standard);
    assert!(config.gpu_profiling);
    assert_eq!(config.ring_buffer_capacity, 300);
}

#[test]
fn profiler_target_defaults_to_editor_viewport() {
    assert_eq!(ProfilerTarget::default(), ProfilerTarget::EditorViewport);
}
