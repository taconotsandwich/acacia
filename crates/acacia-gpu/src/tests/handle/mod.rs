use super::*;

#[test]
fn handle_round_trip() {
    let h: GpuBufferId = Handle::from_parts(42, 7).unwrap();
    assert_eq!(h.index(), 42);
    assert_eq!(h.generation(), 7);
}

#[test]
fn handle_round_trip_max_values() {
    let h: GpuTextureId = Handle::from_parts(u32::MAX, u32::MAX).unwrap();
    assert_eq!(h.index(), u32::MAX);
    assert_eq!(h.generation(), u32::MAX);
}

#[test]
fn placeholder_has_generation_zero() {
    assert_eq!(GpuBufferId::PLACEHOLDER.generation(), 0);
    assert_eq!(GpuBufferId::PLACEHOLDER.index(), u32::MAX);
}

#[test]
fn same_index_different_generation_not_equal() {
    let a: GpuBufferId = Handle::from_parts(1, 1).unwrap();
    let b: GpuBufferId = Handle::from_parts(1, 2).unwrap();
    assert_ne!(a, b);
}

#[test]
fn different_marker_types_are_distinct() {
    let buf: GpuBufferId = Handle::from_parts(0, 1).unwrap();
    let tex: GpuTextureId = Handle::from_parts(0, 1).unwrap();
    // Same bits but different types -- cannot be compared directly.
    // This test just verifies they coexist and have the same bit layout.
    assert_eq!(buf.index(), tex.index());
    assert_eq!(buf.generation(), tex.generation());
}

#[test]
fn handle_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<GpuBufferId>();
    assert_send_sync::<GpuTextureId>();
    assert_send_sync::<GpuTextureViewId>();
    assert_send_sync::<GpuSamplerId>();
    assert_send_sync::<GpuShaderModuleId>();
    assert_send_sync::<GpuRenderPipelineId>();
    assert_send_sync::<GpuComputePipelineId>();
    assert_send_sync::<GpuBindGroupId>();
    assert_send_sync::<GpuBindGroupLayoutId>();
}

#[test]
fn handle_debug_format() {
    let h: GpuBufferId = Handle::from_parts(5, 3).unwrap();
    let debug_str = format!("{:?}", h);
    assert!(debug_str.contains("5"));
    assert!(debug_str.contains("3"));
}

#[test]
fn placeholder_not_equal_to_live_handle() {
    let live: GpuBufferId = Handle::from_parts(u32::MAX, 1).unwrap();
    assert_ne!(live, GpuBufferId::PLACEHOLDER);
}
