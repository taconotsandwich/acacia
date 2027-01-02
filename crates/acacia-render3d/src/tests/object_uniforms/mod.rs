use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_gpu::{BufferStore, FrameUploadBatch};

use super::*;

#[test]
fn slot_zero_is_reserved_and_writes_update_in_place() {
    let mut table = ObjectUniformTable::new();
    assert!(table.is_empty());
    assert_eq!(table.block_len(), 1);
    assert!(!table.has_pending_uploads());

    let e1 = Entity::new(1, 0);
    let e2 = Entity::new(2, 0);
    let red = [1u8; 48];
    let blue = [2u8; 48];
    let pbr = [3u8; 208];

    let s1 = table.set(e1, &red, 1024 * 1024).unwrap();
    let s2 = table.set(e2, &pbr, 1024 * 1024).unwrap();
    assert_eq!(s1, 1);
    assert_eq!(s2, 4);
    assert_eq!(table.len(), 2);
    assert_eq!(table.bytes(e1), Some(red.as_slice()));
    assert_eq!(table.bytes(e2), Some(pbr.as_slice()));
    assert!(table.has_pending_uploads());

    // Identical write keeps the same slot and appends no dirty span.
    table.dirty.clear();
    assert_eq!(table.set(e1, &red, 1024 * 1024), Some(s1));
    assert!(table.dirty.is_empty());

    // Changed write of the same size updates in place.
    assert_eq!(table.set(e1, &blue, 1024 * 1024), Some(s1));
    assert_eq!(table.bytes(e1), Some(blue.as_slice()));
    assert_eq!(table.dirty, vec![(s1, 3)]);
}

#[test]
fn remove_and_size_change_reuse_freelist_slots() {
    let mut table = ObjectUniformTable::new();
    let e1 = Entity::new(1, 0);
    let e2 = Entity::new(2, 0);
    let unlit = [4u8; 48];
    let stylized = [5u8; 128];

    let s1 = table.set(e1, &unlit, 1024 * 1024).unwrap();
    assert_eq!(s1, 1);
    assert!(table.remove(e1));
    assert!(!table.remove(e1));
    assert!(table.slot_of(e1).is_none());

    // Next 3-block allocation reuses slot 1 without growing the table.
    let s2 = table.set(e2, &unlit, 1024 * 1024).unwrap();
    assert_eq!(s2, s1);
    assert_eq!(table.block_len(), 4);

    // Resizing e2 to 8 blocks frees slot 1 and allocates at slot 4.
    let s2_big = table.set(e2, &stylized, 1024 * 1024).unwrap();
    assert_eq!(s2_big, 4);
    assert_eq!(table.slot_of(e2), Some(4));
    assert_eq!(table.set(e1, &unlit, 1024 * 1024), Some(1));
}

#[test]
fn respects_binding_size_cap_and_rejects_unaligned_bytes() {
    let mut table = ObjectUniformTable::new();
    let e1 = Entity::new(1, 0);
    let e2 = Entity::new(2, 0);

    // Unaligned or empty payloads are rejected.
    assert!(table.set(e1, &[], 1024).is_none());
    assert!(table.set(e1, &[1u8; 12], 1024).is_none());

    // Only room for block 0 + one 3-block entry (64 bytes total).
    assert_eq!(table.set(e1, &[1u8; 48], 64), Some(1));
    assert!(table.set(e2, &[2u8; 48], 64).is_none());
    assert_eq!(table.len(), 1);
}

#[test]
fn coalesce_ranges_merges_adjacent_and_overlapping_spans() {
    let mut dirty = vec![(10, 3), (1, 3), (4, 2), (2, 1), (12, 4)];
    assert_eq!(coalesce_ranges(&mut dirty), vec![(1, 6), (10, 16)]);
    assert!(dirty.is_empty());
}

#[test]
fn gpu_upload_allocates_updates_and_grows_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut uploads = FrameUploadBatch::new();
    let mut table = ObjectUniformTable::new();
    assert_eq!(table.upload(&gpu, &mut buffers, &mut uploads).unwrap(), None);

    let limit = gpu.limits().max_storage_buffer_binding_size;
    let first_entity = Entity::new(1, 0);
    table.set(first_entity, &[7u8; 48], limit).unwrap();
    let first_buf = table.upload(&gpu, &mut buffers, &mut uploads).unwrap().unwrap();
    assert!(!table.has_pending_uploads());
    assert_eq!(table.gpu_buffer(), Some(first_buf));

    // In-place update reuses the same GPU buffer.
    table.set(first_entity, &[8u8; 48], limit).unwrap();
    assert_eq!(table.upload(&gpu, &mut buffers, &mut uploads).unwrap(), Some(first_buf));

    // Growing past MIN_CAPACITY_BLOCKS replaces the buffer handle.
    for index in 2..=30u32 {
        table.set(Entity::new(index, 0), &[index as u8; 208], limit).unwrap();
    }
    let grown_buf = table.upload(&gpu, &mut buffers, &mut uploads).unwrap().unwrap();
    assert_ne!(grown_buf, first_buf);
    assert_eq!(table.gpu_buffer(), Some(grown_buf));
}
