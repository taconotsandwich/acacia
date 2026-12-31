use super::*;

#[test]
fn size_and_align_are_pinned() {
    assert_eq!(std::mem::size_of::<SpriteInstance>(), 48);
    assert_eq!(std::mem::align_of::<SpriteInstance>(), 4);
}

#[test]
fn flags_atlas_round_trip() {
    let bits = pack_flags_atlas_with_layer(true, false, 0x1234, 42);
    assert!(unpack_flip_x(bits));
    assert!(!unpack_flip_y(bits));
    assert_eq!(unpack_atlas_index(bits), 0x1234);
    assert_eq!(unpack_sort_layer(bits), 42);
}

#[test]
fn flags_atlas_clamps_atlas_index_to_16_bits() {
    for raw in [INSTANCE_ATLAS_MASK + 1, 0x1234_0000, 0xFFFF_FFFF] {
        let bits = pack_flags_atlas_with_layer(false, true, raw, 255);
        assert_eq!(
            unpack_atlas_index(bits),
            INSTANCE_ATLAS_MASK,
            "atlas index {raw:#x} must clamp to 16 bits instead of wrapping"
        );
        assert_eq!(unpack_sort_layer(bits), 255);
        assert!(unpack_flip_y(bits));
    }
}

#[test]
fn quantize_color_round_trip_white_and_black() {
    assert_eq!(quantize_color([1.0; 4]), [255; 4]);
    assert_eq!(quantize_color([0.0; 4]), [0; 4]);
}

#[test]
fn quantize_color_clamps_out_of_range() {
    assert_eq!(quantize_color([-1.0, 0.0, 0.5, 2.0]), [0, 0, 128, 255]);
}

#[test]
fn quantize_unorm16_endpoints_are_exact() {
    assert_eq!(quantize_unorm16(0.0), 0);
    assert_eq!(quantize_unorm16(1.0), 65535);
}

#[test]
fn pack_region_uv_packs_four_values() {
    let r = pack_region_uv(0.0, 0.0, 1.0, 1.0);
    assert_eq!(r, [0, 0, 65535, 65535]);
}

#[test]
fn vertex_layout_stride_matches_struct_size() {
    let layout = vertex_buffer_layout();
    assert_eq!(layout.array_stride, 48);
    assert_eq!(layout.step_mode, VertexStepMode::Instance);
    assert_eq!(layout.attributes.len(), 7);
}
