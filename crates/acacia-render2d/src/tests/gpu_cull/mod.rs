use super::*;
use acacia_app::{SortLayer, SortOrder};

#[test]
fn bindless_capacities_respect_features_and_limits() {
    let required =
        GraphicsFeatures::TEXTURE_BINDING_ARRAY | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX;
    assert_eq!(bindless_capacities(GraphicsFeatures::empty(), 128), (0, 0));
    assert_eq!(
        bindless_capacities(GraphicsFeatures::TEXTURE_BINDING_ARRAY, 128),
        (0, 0)
    );
    assert_eq!(bindless_capacities(required, 0), (0, 0));
    assert_eq!(bindless_capacities(required, 32), (32, 0));
    assert_eq!(bindless_capacities(required, 80), (64, 16));
    assert_eq!(bindless_capacities(required, 256), (64, 64));
}

#[test]
fn can_use_bindless_checks_atlas_and_normal_bounds() {
    assert!(can_use_bindless(4, 1, false, 64, 0));
    assert!(can_use_bindless(64, 1, false, 64, 0));
    assert!(!can_use_bindless(65, 1, false, 64, 64));
    assert!(!can_use_bindless(1, 1, false, 0, 0));
    assert!(!can_use_bindless(4, 1, true, 64, 0));
    assert!(can_use_bindless(4, 16, true, 64, 64));
    assert!(!can_use_bindless(4, 65, true, 64, 64));
}

#[test]
fn can_use_gpu_indirect_gates_bindless_and_first_instance() {
    assert!(can_use_gpu_indirect(true, 16, 4, true, true, 5, false));
    assert!(!can_use_gpu_indirect(true, 16, 4, true, false, 2, true));
    assert!(can_use_gpu_indirect(true, 16, 4, true, false, 1, true));
    assert!(can_use_gpu_indirect(false, 1, 1, true, true, 3, true));
    assert!(!can_use_gpu_indirect(false, 1, 1, false, true, 1, false));
    assert!(!can_use_gpu_indirect(false, 2, 1, false, true, 1, true));
    assert!(!can_use_gpu_indirect(false, 1, 2, true, true, 1, true));
}

#[test]
fn next_sort_capacity_and_workgroups() {
    assert_eq!(next_sort_capacity(0), 64);
    assert_eq!(next_sort_capacity(64), 64);
    assert_eq!(next_sort_capacity(65), 128);
    assert_eq!(compute_workgroups(0), 0);
    assert_eq!(compute_workgroups(1), 1);
    assert_eq!(compute_workgroups(64), 1);
    assert_eq!(compute_workgroups(65), 2);
}

#[test]
fn build_pass_uniform_buffer_aligns_each_pass() {
    let layout = KeyedSortLayout::new(4, 4);
    let (bytes, offsets) = build_pass_uniform_buffer(layout, 256);
    assert_eq!(offsets.len(), layout.passes().len());
    assert_eq!(bytes.len(), offsets.len() * 256);
    for (i, &offset) in offsets.iter().enumerate() {
        assert_eq!(offset, (i * 256) as u32);
    }

    let trivial = KeyedSortLayout::new(1, 4);
    let (trivial_bytes, trivial_offsets) = build_pass_uniform_buffer(trivial, 64);
    assert!(trivial_offsets.is_empty());
    assert_eq!(trivial_bytes.len(), 64);
}

#[test]
fn build_slice_schedule_coalesces_equal_boundaries_and_preserves_order() {
    let empty = build_slice_schedule(&[]);
    assert_eq!(empty.slice_count(), 1);
    assert!(empty.boundary_keys.is_empty());
    assert!(empty.non_sprite_groups.is_empty());

    let k0 = acacia_render::sort_key::encode(SortLayer::new(0), false, SortOrder::new(0), 0.0, 0, 0);
    let k1 = acacia_render::sort_key::encode(
        SortLayer::new(0),
        true,
        SortOrder::new(0),
        0.0,
        acacia_render::sort_key::MAX_ATLAS_INDEX,
        0x7FFF,
    );
    let k2 = acacia_render::sort_key::encode(SortLayer::new(1), false, SortOrder::new(0), 0.0, 0, 0);
    let schedule = build_slice_schedule(&[k0, k0, k1, k2, k2, k2]);
    assert_eq!(schedule.slice_count(), 4);
    assert_eq!(schedule.boundary_keys.len(), 3);
    assert_eq!(schedule.non_sprite_groups, vec![0..2, 2..3, 3..6]);
    assert_eq!(schedule.boundary_keys[0][3], 0);
    assert_eq!(schedule.boundary_keys[1][3], u32::MAX);
}
