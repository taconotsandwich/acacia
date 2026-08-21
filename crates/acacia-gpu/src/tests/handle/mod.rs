use super::*;

#[test]
fn handle_round_trip() {
    let h: BufferHandle = Handle::new(42, 7);
    assert_eq!(h.index(), 42);
    assert_eq!(h.generation(), 7);
}

#[test]
fn handle_round_trip_max_values() {
    let h: TextureHandle = Handle::new(u32::MAX, u32::MAX);
    assert_eq!(h.index(), u32::MAX);
    assert_eq!(h.generation(), u32::MAX);
}

#[test]
fn placeholder_has_generation_zero() {
    assert_eq!(BufferHandle::PLACEHOLDER.generation(), 0);
    assert_eq!(BufferHandle::PLACEHOLDER.index(), u32::MAX);
}

#[test]
fn same_index_different_generation_not_equal() {
    let a: BufferHandle = Handle::new(1, 1);
    let b: BufferHandle = Handle::new(1, 2);
    assert_ne!(a, b);
}

#[test]
fn different_marker_types_are_distinct() {
    let buf: BufferHandle = Handle::new(0, 1);
    let tex: TextureHandle = Handle::new(0, 1);
    // Same bits but different types -- cannot be compared directly.
    // This test just verifies they coexist and have the same bit layout.
    assert_eq!(buf.index(), tex.index());
    assert_eq!(buf.generation(), tex.generation());
}

#[test]
fn handle_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<BufferHandle>();
    assert_send_sync::<TextureHandle>();
    assert_send_sync::<SamplerHandle>();
    assert_send_sync::<ShaderModuleHandle>();
    assert_send_sync::<RenderPipelineHandle>();
    assert_send_sync::<ComputePipelineHandle>();
    assert_send_sync::<BindGroupHandle>();
    assert_send_sync::<BindGroupLayoutHandle>();
}

#[test]
fn handle_debug_format() {
    let h: BufferHandle = Handle::new(5, 3);
    let debug_str = format!("{:?}", h);
    assert!(debug_str.contains("5"));
    assert!(debug_str.contains("3"));
}

#[test]
fn placeholder_not_equal_to_live_handle() {
    let live: BufferHandle = Handle::new(u32::MAX, 1);
    assert_ne!(live, BufferHandle::PLACEHOLDER);
}
