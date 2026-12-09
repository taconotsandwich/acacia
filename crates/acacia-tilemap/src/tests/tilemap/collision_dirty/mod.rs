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
