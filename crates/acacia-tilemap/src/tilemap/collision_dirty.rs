pub const TILEMAP_COLLISION_CHUNK_SIZE: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TilemapCollisionChunk {
    pub x: u32,
    pub y: u32,
}

impl TilemapCollisionChunk {
    pub const fn from_tile(x: u32, y: u32) -> Self {
        Self {
            x: x / TILEMAP_COLLISION_CHUNK_SIZE,
            y: y / TILEMAP_COLLISION_CHUNK_SIZE,
        }
    }

    pub(crate) const fn min_tile(self) -> (u32, u32) {
        (
            self.x.saturating_mul(TILEMAP_COLLISION_CHUNK_SIZE),
            self.y.saturating_mul(TILEMAP_COLLISION_CHUNK_SIZE),
        )
    }
}

#[cfg(test)]
#[path = "../tests/tilemap/collision_dirty/mod.rs"]
mod tests;
