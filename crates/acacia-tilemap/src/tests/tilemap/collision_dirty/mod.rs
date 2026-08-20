use super::*;

#[test]
fn tile_coordinates_map_to_fixed_chunks() {
    assert_eq!(
        TilemapCollisionChunk::from_tile(63, 63),
        TilemapCollisionChunk { x: 0, y: 0 }
    );
    assert_eq!(
        TilemapCollisionChunk::from_tile(64, 63),
        TilemapCollisionChunk { x: 1, y: 0 }
    );
    assert_eq!(
        TilemapCollisionChunk::from_tile(127, 128),
        TilemapCollisionChunk { x: 1, y: 2 }
    );
}

#[test]
fn chunk_marks_are_deduplicated_and_revision_filtered() {
    let mut dirty = TilemapCollisionDirty::all(1);
    dirty.mark_tile(1, 1, 2);
    dirty.mark_tile(2, 2, 3);
    dirty.mark_tile(80, 2, 4);

    assert_eq!(dirty.since(0), TilemapCollisionInvalidation::All);
    assert_eq!(
        dirty.since(1),
        TilemapCollisionInvalidation::Chunks(vec![
            TilemapCollisionChunk { x: 0, y: 0 },
            TilemapCollisionChunk { x: 1, y: 0 },
        ])
    );
    assert_eq!(
        dirty.since(3),
        TilemapCollisionInvalidation::Chunks(vec![TilemapCollisionChunk { x: 1, y: 0 }])
    );
}

#[test]
fn full_mark_supersedes_older_chunks() {
    let mut dirty = TilemapCollisionDirty::all(1);
    dirty.mark_tile(1, 1, 2);
    dirty.mark_all(3);

    assert_eq!(dirty.since(2), TilemapCollisionInvalidation::All);
    assert_eq!(dirty.since(3), TilemapCollisionInvalidation::None);
}

#[test]
fn revision_filter_handles_wraparound() {
    let mut dirty = TilemapCollisionDirty::all(u64::MAX);
    dirty.mark_tile(0, 0, 1);

    assert_eq!(
        dirty.since(u64::MAX),
        TilemapCollisionInvalidation::Chunks(vec![TilemapCollisionChunk { x: 0, y: 0 }])
    );
}
