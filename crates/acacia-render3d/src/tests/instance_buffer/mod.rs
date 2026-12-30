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

#[test]
fn billboard_sizing_bounds_and_base_matrix_sanitize_inputs() {
    use glam::{Mat4, Vec2, Vec3, Vec4};

    assert_eq!(INSTANCE_FLAG_BILLBOARD, 1);

    // Positive, negative, zero, tiny, and non-finite authored sizes.
    assert_eq!(sanitize_billboard_size(Vec2::new(2.5, -3.5)), Vec2::new(2.5, 3.5));
    assert_eq!(sanitize_billboard_size(Vec2::ZERO), Vec2::splat(0.001));
    assert_eq!(
        sanitize_billboard_size(Vec2::new(0.0002, 0.001)),
        Vec2::new(0.001, 0.001)
    );
    assert_eq!(sanitize_billboard_size(Vec2::new(f32::NAN, 4.0)), Vec2::new(1.0, 4.0));
    assert_eq!(
        sanitize_billboard_size(Vec2::new(2.0, f32::INFINITY)),
        Vec2::new(2.0, 1.0)
    );
    assert_eq!(
        sanitize_billboard_size(Vec2::new(f32::NEG_INFINITY, -0.5)),
        Vec2::new(1.0, 0.5)
    );

    // Extents multiply sanitized size by clamped |scale.xy| and guard non-finite scale.
    assert_eq!(
        billboard_extents(Vec2::new(2.0, 3.0), Vec3::new(4.0, -5.0, 9.0)),
        Vec2::new(8.0, 15.0)
    );
    assert_eq!(
        billboard_extents(Vec2::new(2.0, 3.0), Vec3::ZERO),
        Vec2::new(0.002, 0.003)
    );
    assert_eq!(
        billboard_extents(Vec2::new(2.0, 3.0), Vec3::new(f32::NAN, 2.0, 1.0)),
        Vec2::new(2.0, 6.0)
    );
    assert_eq!(
        billboard_extents(Vec2::new(2.0, 3.0), Vec3::new(4.0, f32::INFINITY, 1.0)),
        Vec2::new(8.0, 3.0)
    );

    // Bounding radius picks max(size.x, size.y) * max(scale.length(), 1.0) * 0.5.
    assert_eq!(billboard_bounding_radius(Vec2::new(4.0, 2.0), Vec3::splat(0.2)), 2.0);
    assert_eq!(
        billboard_bounding_radius(Vec2::new(2.0, 6.0), Vec3::new(3.0, 4.0, 0.0)),
        15.0
    );
    assert_eq!(
        billboard_bounding_radius(Vec2::new(4.0, 2.0), Vec3::new(f32::NAN, 1.0, 0.0)),
        2.0
    );
    assert_eq!(
        billboard_bounding_radius(Vec2::new(4.0, 2.0), Vec3::new(f32::INFINITY, 1.0, 0.0)),
        2.0
    );
    // A non-finite size counts as 1.0.
    assert!((billboard_bounding_radius(Vec2::new(f32::NAN, 0.0), Vec3::X) - 0.5).abs() < 1e-5);
    assert!((billboard_bounding_radius(Vec2::new(4.0, 2.0), Vec3::ONE) - 4.0 * 3.0_f32.sqrt() * 0.5).abs() < 1e-5);

    // Base matrix stores extents in m[0].x / m[1].y, +Z in m[2], and center in m[3].
    let matrix = billboard_instance_matrix(Vec3::new(1.5, -2.5, 3.5), Vec2::new(4.0, 5.0));
    assert_eq!(
        matrix,
        Mat4::from_cols(
            Vec4::new(4.0, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 5.0, 0.0, 0.0),
            Vec4::Z,
            Vec4::new(1.5, -2.5, 3.5, 1.0),
        )
    );
}

#[test]
fn instance_flags_pack_low_flags_and_override_slot() {
    assert_eq!(INSTANCE_FLAG_BILLBOARD, 1);
    assert_eq!(INSTANCE_FLAG_NO_RECEIVE_SHADOWS, 2);
    assert_eq!(INSTANCE_FLAG_BILLBOARD & INSTANCE_FLAG_NO_RECEIVE_SHADOWS, 0);
    assert_eq!(pack_instance_flags(0, 0), 0);
    assert_eq!(pack_instance_flags(INSTANCE_FLAG_BILLBOARD, 0), INSTANCE_FLAG_BILLBOARD);
    assert_eq!(
        pack_instance_flags(INSTANCE_FLAG_BILLBOARD | INSTANCE_FLAG_NO_RECEIVE_SHADOWS, 0),
        3
    );

    for low in [
        0u32,
        INSTANCE_FLAG_BILLBOARD,
        INSTANCE_FLAG_NO_RECEIVE_SHADOWS,
        INSTANCE_FLAG_BILLBOARD | INSTANCE_FLAG_NO_RECEIVE_SHADOWS,
        INSTANCE_FLAGS_MASK,
    ] {
        for slot in [0u32, 1, 42, INSTANCE_MAX_OVERRIDE_SLOT] {
            let packed = pack_instance_flags(low, slot);
            assert_eq!(instance_low_flags(packed), low);
            assert_eq!(instance_override_slot(packed), slot);
            assert_eq!(
                (packed & INSTANCE_FLAG_BILLBOARD) != 0,
                (low & INSTANCE_FLAG_BILLBOARD) != 0
            );
            assert_eq!(
                (packed & INSTANCE_FLAG_NO_RECEIVE_SHADOWS) != 0,
                (low & INSTANCE_FLAG_NO_RECEIVE_SHADOWS) != 0
            );
        }
    }
}
