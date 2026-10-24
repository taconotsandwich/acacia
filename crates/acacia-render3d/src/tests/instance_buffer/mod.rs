use super::*;

#[test]
fn instance_data_size() {
    assert_eq!(std::mem::size_of::<InstanceData>(), 176);
}

#[test]
fn instance_data_is_pod() {
    // If this compiles, InstanceData satisfies Pod + Zeroable.
    let _zero: InstanceData = bytemuck::Zeroable::zeroed();
    let bytes: &[u8] = bytemuck::bytes_of(&_zero);
    assert_eq!(bytes.len(), 176);
}

#[test]
fn push_clear_len() {
    let mut buf = InstanceBuffer::new();
    assert!(buf.is_empty());
    assert_eq!(buf.len(), 0);
    assert_eq!(buf.crossfade_count(), 0);
    assert_eq!(buf.non_crossfade_count(), 0);

    buf.push(bytemuck::Zeroable::zeroed());
    assert_eq!(buf.len(), 1);
    assert!(!buf.is_empty());
    assert_eq!(buf.crossfade_count(), 0);
    assert_eq!(buf.non_crossfade_count(), 1);

    buf.push(bytemuck::Zeroable::zeroed());
    assert_eq!(buf.len(), 2);
    assert_eq!(buf.crossfade_count(), 0);
    assert_eq!(buf.non_crossfade_count(), 2);

    buf.clear();
    assert_eq!(buf.len(), 0);
    assert!(buf.is_empty());
    assert_eq!(buf.crossfade_count(), 0);
}

fn make_instance(entity_index: u32, crossfade: f32) -> InstanceData {
    let mut zero: InstanceData = bytemuck::Zeroable::zeroed();
    zero.entity_index = entity_index;
    zero.crossfade_factor = crossfade;
    zero
}

#[test]
fn push_partitions_non_crossfade_before_crossfade() {
    // Interleaved insertion order — partition invariant must hold regardless.
    let mut buf = InstanceBuffer::new();
    buf.push(make_instance(10, 0.5));
    buf.push(make_instance(20, 0.0));
    buf.push(make_instance(30, 0.25));
    buf.push(make_instance(40, 0.0));

    assert_eq!(buf.len(), 4);
    assert_eq!(buf.non_crossfade_count(), 2);
    assert_eq!(buf.crossfade_count(), 2);

    let records: &[InstanceData] = bytemuck::cast_slice(buf.as_bytes());
    // Leading prefix: all non-crossfade.
    assert_eq!(records[0].crossfade_factor, 0.0);
    assert_eq!(records[1].crossfade_factor, 0.0);
    // Trailing suffix: all crossfade.
    assert_ne!(records[2].crossfade_factor, 0.0);
    assert_ne!(records[3].crossfade_factor, 0.0);
}

#[test]
fn push_all_crossfade_yields_all_in_crossfade_partition() {
    let mut buf = InstanceBuffer::new();
    buf.push(make_instance(1, 0.5));
    buf.push(make_instance(2, 0.75));
    assert_eq!(buf.crossfade_count(), 2);
    assert_eq!(buf.non_crossfade_count(), 0);
}

#[test]
fn push_all_non_crossfade_yields_all_in_non_crossfade_partition() {
    let mut buf = InstanceBuffer::new();
    buf.push(make_instance(1, 0.0));
    buf.push(make_instance(2, 0.0));
    assert_eq!(buf.crossfade_count(), 0);
    assert_eq!(buf.non_crossfade_count(), 2);
}

#[test]
fn as_bytes_returns_correct_count() {
    let mut buf = InstanceBuffer::new();
    assert!(buf.as_bytes().is_empty());

    buf.push(bytemuck::Zeroable::zeroed());
    assert_eq!(buf.as_bytes().len(), 176);

    buf.push(bytemuck::Zeroable::zeroed());
    assert_eq!(buf.as_bytes().len(), 352);
}

#[test]
fn with_capacity_sets_capacity() {
    let buf = InstanceBuffer::with_capacity(8192);
    assert_eq!(buf.capacity(), 8192);
    assert!(buf.is_empty());
}

#[test]
fn try_push_respects_capacity() {
    let mut buf = InstanceBuffer::with_capacity(1);
    assert!(buf.try_push(bytemuck::Zeroable::zeroed()));
    assert!(!buf.try_push(bytemuck::Zeroable::zeroed()));
    assert_eq!(buf.len(), 1);
}

#[test]
fn data_exposes_staged_instances() {
    let mut buf = InstanceBuffer::new();
    let instance = InstanceData {
        entity_index: 42,
        ..bytemuck::Zeroable::zeroed()
    };
    buf.push(instance);

    assert_eq!(buf.data()[0].entity_index, 42);
}
