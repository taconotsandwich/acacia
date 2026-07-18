use super::*;

fn dummy_heightmap_snapshot(coord: UVec2, before: u8, after: u8) -> TerrainEditSnapshot {
    TerrainEditSnapshot::for_heightmap(
        coord,
        TexelRect::single(0, 0),
        vec![before; 2],
        vec![after; 2],
    )
    .unwrap()
}

#[test]
fn snapshot_constructors_reject_size_mismatch() {
    let err = TerrainEditSnapshot::for_heightmap(
        UVec2::ZERO,
        TexelRect::single(0, 0),
        vec![1; 4],
        vec![2; 8],
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SnapshotError::HeightmapSizeMismatch {
            before: 4,
            after: 8
        }
    ));

    let err = TerrainEditSnapshot::for_splatmap(
        UVec2::ZERO,
        TexelRect::single(0, 0),
        0,
        vec![1; 4],
        vec![2; 8],
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SnapshotError::SplatmapSizeMismatch {
            chunk: 0,
            before: 4,
            after: 8
        }
    ));

    let err = TerrainEditSnapshot::for_holes(
        UVec2::ZERO,
        TexelRect::single(0, 0),
        vec![0; 1],
        vec![0; 2],
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SnapshotError::HolesSizeMismatch {
            before: 1,
            after: 2
        }
    ));
}

#[test]
fn estimated_bytes_sums_all_channels() {
    let s = TerrainEditSnapshot {
        tile_coord: UVec2::ZERO,
        region: TexelRect::single(0, 0),
        before_heightmap: Some(vec![0u8; 4]),
        after_heightmap: Some(vec![0u8; 4]),
        before_splatmaps: vec![SplatmapSnapshot {
            chunk_index: 0,
            bytes: vec![0u8; 16],
        }],
        after_splatmaps: vec![SplatmapSnapshot {
            chunk_index: 0,
            bytes: vec![0u8; 16],
        }],
        before_holes: Some(vec![0u32; 2]), // 2 * 4 bytes
        after_holes: Some(vec![0u32; 2]),
    };
    assert_eq!(s.estimated_bytes(), 4 + 4 + 16 + 16 + 8 + 8);
}

#[test]
fn push_increments_undo_len_and_clears_redo() {
    let mut stack = UndoStack::new();
    assert_eq!(stack.undo_len(), 0);
    stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 0, 1));
    assert_eq!(stack.undo_len(), 1);
    stack.undo();
    assert_eq!(stack.redo_len(), 1);
    // A new push must clear the redo stack.
    stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 2, 3));
    assert_eq!(stack.redo_len(), 0);
}

#[test]
fn capacity_zero_disables_history() {
    let mut stack = UndoStack::with_capacity(0);
    stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 0, 1));
    assert_eq!(stack.undo_len(), 0);
    assert!(stack.undo().is_none());
}

#[test]
fn capacity_caps_oldest_entry_eviction() {
    let mut stack = UndoStack::with_capacity(2);
    stack.push(dummy_heightmap_snapshot(UVec2::new(1, 0), 0, 1));
    stack.push(dummy_heightmap_snapshot(UVec2::new(2, 0), 0, 2));
    stack.push(dummy_heightmap_snapshot(UVec2::new(3, 0), 0, 3));
    assert_eq!(stack.undo_len(), 2);
    // The first snapshot should have been evicted; latest two
    // remain in insertion order.
    let s = stack.undo().unwrap();
    assert_eq!(s.tile_coord, UVec2::new(3, 0));
    let s = stack.undo().unwrap();
    assert_eq!(s.tile_coord, UVec2::new(2, 0));
    assert!(stack.undo().is_none());
}

#[test]
fn undo_then_redo_returns_to_same_snapshot() {
    let mut stack = UndoStack::new();
    let s = dummy_heightmap_snapshot(UVec2::new(7, 0), 10, 20);
    stack.push(s.clone());
    let undone = stack.undo().unwrap().clone();
    assert_eq!(undone, s);
    let redone = stack.redo().unwrap().clone();
    assert_eq!(redone, s);
    assert_eq!(stack.undo_len(), 1);
    assert_eq!(stack.redo_len(), 0);
}

/// Spec §15 Phase Gate integration test (line 1861): sculpt a
/// region, capture snapshot, undo, assert heightmap matches
/// pre-edit, redo, assert heightmap matches post-edit.
#[test]
fn undo_redo_round_trip_restores_heightmap_bytes() {
    let resolution = 17u32;
    let before = vec![0u8; (resolution * resolution) as usize * 2];
    // Simulate a stroke that increased every byte to u16::MAX.
    let after = vec![0xFFu8; (resolution * resolution) as usize * 2];

    let region = TexelRect::new(2, 3, 5, 4);
    let crop_before = crop_heightmap(&before, resolution, region, 2);
    let crop_after = crop_heightmap(&after, resolution, region, 2);

    let snapshot = TerrainEditSnapshot::for_heightmap(
        UVec2::ZERO,
        region,
        crop_before.clone(),
        crop_after.clone(),
    )
    .unwrap();

    // Apply "after" to a fresh tile.
    let mut tile_bytes = before.clone();
    paste_heightmap(&mut tile_bytes, resolution, region, 2, &crop_after);
    // Undo: paste "before".
    paste_heightmap(
        &mut tile_bytes,
        resolution,
        region,
        2,
        snapshot.before_heightmap.as_ref().unwrap(),
    );
    assert_eq!(tile_bytes, before);
    // Redo: paste "after".
    paste_heightmap(
        &mut tile_bytes,
        resolution,
        region,
        2,
        snapshot.after_heightmap.as_ref().unwrap(),
    );
    // Affected region matches "after".
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let idx = ((y as usize) * resolution as usize + x as usize) * 2;
            assert_eq!(tile_bytes[idx], 0xFF);
            assert_eq!(tile_bytes[idx + 1], 0xFF);
        }
    }
    // Untouched region stays zero (probe texel (0, 0)).
    assert_eq!(tile_bytes[0], 0);
    assert_eq!(tile_bytes[1], 0);
}

#[test]
fn crop_and_paste_heightmap_round_trip() {
    let resolution = 8u32;
    let mut source = vec![0u8; (resolution * resolution) as usize * 2];
    for (i, b) in source.iter_mut().enumerate() {
        *b = i as u8;
    }
    let region = TexelRect::new(1, 2, 3, 4);
    let crop = crop_heightmap(&source, resolution, region, 2);
    // Sanity: expected length.
    assert_eq!(crop.len(), 3 * 4 * 2);

    let mut dest = vec![0u8; (resolution * resolution) as usize * 2];
    paste_heightmap(&mut dest, resolution, region, 2, &crop);
    // Cropped region of `dest` should equal cropped region of
    // `source`.
    let recrop = crop_heightmap(&dest, resolution, region, 2);
    assert_eq!(recrop, crop);
}

#[test]
fn crop_heightmap_clips_empty_for_out_of_bounds_region() {
    let resolution = 4u32;
    let source = vec![0u8; (resolution * resolution) as usize * 2];
    let region = TexelRect::new(100, 100, 5, 5);
    let crop = crop_heightmap(&source, resolution, region, 2);
    assert!(crop.is_empty());
}

#[test]
fn crop_hole_mask_packs_bits_in_row_major_order() {
    let mut mask = HoleMask::new(8);
    // Inside the region: (2, 2) and (3, 3). Outside: (0, 0), (7, 7).
    mask.set_hole(2, 2, true).unwrap();
    mask.set_hole(3, 3, true).unwrap();
    mask.set_hole(0, 0, true).unwrap();
    mask.set_hole(7, 7, true).unwrap();
    let region = TexelRect::new(2, 2, 2, 2);
    let cropped = crop_hole_mask(&mask, region);
    // Layout: bit 0 = (2,2), bit 1 = (3,2), bit 2 = (2,3), bit 3 = (3,3).
    let bit = |i: usize| (cropped[i / 32] >> (i % 32)) & 1 != 0;
    assert!(bit(0), "(2,2) should be set");
    assert!(!bit(1), "(3,2) should be unset");
    assert!(!bit(2), "(2,3) should be unset");
    assert!(bit(3), "(3,3) should be set");
    // Region bit count is 4; cropped vector should be exactly one word.
    assert_eq!(cropped.len(), 1);
}

/// Critical fix: round-trip a hole-mask region through
/// `crop_hole_mask` -> `paste_hole_mask` and verify that bits
/// outside the region are untouched. The original word-aligned
/// `crop_hole_mask` could write neighbouring rows' bits on
/// paste, silently corrupting an undo stroke at any non-word
/// resolution.
#[test]
fn hole_mask_crop_paste_round_trip_does_not_disturb_outside_bits() {
    let resolution = 17u32;
    // Sentinel bits OUTSIDE the region we will edit.
    let mut original = HoleMask::new(resolution);
    for &(x, y) in &[(0u32, 0), (16, 16), (15, 0), (0, 15), (8, 16)] {
        original.set_hole(x, y, true).unwrap();
    }
    // Edited mask: change only bits inside region (3, 4, 5, 5).
    let region = TexelRect::new(3, 4, 5, 5);
    let mut edited = original.clone();
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let new_bit = (x + y) % 2 == 0;
            edited.set_hole(x, y, new_bit).unwrap();
        }
    }
    // Snapshot before/after.
    let before_snap = crop_hole_mask(&original, region);
    let after_snap = crop_hole_mask(&edited, region);

    // Undo: apply the "before" snapshot to the edited mask and
    // assert it matches the original byte-for-byte.
    let mut undo_target = edited.clone();
    paste_hole_mask(&mut undo_target, region, &before_snap);
    for y in 0..resolution {
        for x in 0..resolution {
            assert_eq!(
                undo_target.is_hole(x, y).unwrap(),
                original.is_hole(x, y).unwrap(),
                "undo: bit at ({x}, {y}) drifted from original",
            );
        }
    }

    // Redo: apply the "after" snapshot to the now-undone mask
    // and assert it matches the edited mask byte-for-byte.
    let mut redo_target = undo_target.clone();
    paste_hole_mask(&mut redo_target, region, &after_snap);
    for y in 0..resolution {
        for x in 0..resolution {
            assert_eq!(
                redo_target.is_hole(x, y).unwrap(),
                edited.is_hole(x, y).unwrap(),
                "redo: bit at ({x}, {y}) drifted from edited",
            );
        }
    }
}

/// Critical fix: paint-stroke undo round-trip via
/// `crop_splatmap` + `paste_splatmap`. Confirms paint strokes
/// can be undone/redone losslessly.
#[test]
fn splatmap_crop_paste_round_trip() {
    let resolution = 17u32;
    let pixel_count = (resolution * resolution) as usize;
    let mut original = vec![0u8; pixel_count * 4];
    for (i, b) in original.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let region = TexelRect::new(2, 3, 5, 4);
    let mut edited = original.clone();
    // Simulate a paint stroke: zero the region.
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let idx = ((y as usize) * resolution as usize + x as usize) * 4;
            edited[idx..idx + 4].copy_from_slice(&[0u8; 4]);
        }
    }
    let before_snap = crop_splatmap(&original, resolution, region);
    let after_snap = crop_splatmap(&edited, resolution, region);
    assert_eq!(before_snap.len(), 5 * 4 * 4);
    assert_eq!(after_snap.len(), 5 * 4 * 4);

    let mut undo_target = edited.clone();
    paste_splatmap(&mut undo_target, resolution, region, &before_snap);
    assert_eq!(undo_target, original, "undo must restore exact bytes");

    let mut redo_target = undo_target.clone();
    paste_splatmap(&mut redo_target, resolution, region, &after_snap);
    assert_eq!(redo_target, edited, "redo must restore the edit");
}

/// Word-boundary stress test for the hole-mask round-trip.
/// The `HoleMask` packs 32 bits per word in row-major order, so
/// any rectangle whose row stride is not a multiple of 32
/// straddles word boundaries. Indices 31, 32, 63, 64 are the
/// canonical regression cases per the original spec test for
/// `HoleMask::set_hole`/`is_hole`. Round-tripping a region that
/// crosses these boundaries must produce byte-identical bits.
#[test]
fn hole_mask_crop_paste_round_trip_at_word_boundaries() {
    // Resolution chosen so several rows cross word boundaries:
    // row 0 starts at bit 0, row 1 at bit 33, row 2 at bit 66,
    // ... which crosses 31/32, 63/64 etc.
    let resolution = 33u32;
    let mut original = HoleMask::new(resolution);
    // Punch sentinel bits at the spec's regression indices.
    for &(x, y) in &[
        (0, 0),
        (31, 0),
        (32, 0),
        (0, 1),
        (31, 1),
        (32, 1),
        (15, 2),
        (16, 2),
        (17, 2),
        (32, 32),
    ] {
        original.set_hole(x, y, true).unwrap();
    }
    // Edit a region whose origin is NOT word-aligned (x=3,
    // width=29 straddles the first word boundary at bit 32 in
    // every row but stays inside resolution=33).
    let region = TexelRect::new(3, 1, 29, 5);
    let mut edited = original.clone();
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let new_bit = (x ^ y) % 3 == 0;
            edited.set_hole(x, y, new_bit).unwrap();
        }
    }
    let before = crop_hole_mask(&original, region);
    let after = crop_hole_mask(&edited, region);

    // Undo edited -> original.
    let mut undo_target = edited.clone();
    paste_hole_mask(&mut undo_target, region, &before);
    for y in 0..resolution {
        for x in 0..resolution {
            assert_eq!(
                undo_target.is_hole(x, y).unwrap(),
                original.is_hole(x, y).unwrap(),
                "undo: word-boundary bit at ({x}, {y}) drifted",
            );
        }
    }

    // Redo original -> edited.
    let mut redo_target = undo_target.clone();
    paste_hole_mask(&mut redo_target, region, &after);
    for y in 0..resolution {
        for x in 0..resolution {
            assert_eq!(
                redo_target.is_hole(x, y).unwrap(),
                edited.is_hole(x, y).unwrap(),
                "redo: word-boundary bit at ({x}, {y}) drifted",
            );
        }
    }
}

#[test]
fn paste_hole_mask_short_snapshot_is_noop() {
    // Snapshot smaller than the region's word count must not
    // panic or write partial garbage. The clip-then-noop branch
    // protects against malformed deserialised undo files.
    let mut mask = HoleMask::new(8);
    mask.set_hole(3, 3, true).unwrap();
    let region = TexelRect::new(3, 3, 4, 4);
    paste_hole_mask(&mut mask, region, &[]);
    // The single original bit must still be set.
    assert!(mask.is_hole(3, 3).unwrap());
}

#[test]
fn tile_sample_data_borrows_tile_buffers() {
    use crate::data::HeightmapFormat;
    let tile = crate::data::TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: vec![0xFFu8; 17 * 17 * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(17),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    let sample = tile_sample_data(&tile, HeightmapFormat::R16Unorm, 17);
    assert_eq!(sample.heightmap.len(), 17 * 17 * 2);
    assert_eq!(sample.format, HeightmapFormat::R16Unorm);
    assert_eq!(sample.resolution, 17);
    assert!(sample.hole_mask.is_some());
}
