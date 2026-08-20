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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TilemapCollisionInvalidation {
    None,
    All,
    Chunks(Vec<TilemapCollisionChunk>),
}

#[derive(Debug, Clone)]
struct DirtyChunk {
    chunk: TilemapCollisionChunk,
    revision: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct TilemapCollisionDirty {
    all_revision: u64,
    chunks: Vec<DirtyChunk>,
}

impl TilemapCollisionDirty {
    pub(crate) fn all(revision: u64) -> Self {
        Self {
            all_revision: revision,
            chunks: Vec::new(),
        }
    }

    pub(crate) fn mark_all(&mut self, revision: u64) {
        self.all_revision = revision;
        self.chunks.clear();
    }

    pub(crate) fn mark_tile(&mut self, x: u32, y: u32, revision: u64) {
        let chunk = TilemapCollisionChunk::from_tile(x, y);
        match self
            .chunks
            .binary_search_by_key(&chunk, |dirty| dirty.chunk)
        {
            Ok(index) => self.chunks[index].revision = revision,
            Err(index) => self.chunks.insert(index, DirtyChunk { chunk, revision }),
        }
    }

    pub(crate) fn since(&self, revision: u64) -> TilemapCollisionInvalidation {
        if revision_is_newer(self.all_revision, revision) {
            return TilemapCollisionInvalidation::All;
        }

        let chunks: Vec<_> = self
            .chunks
            .iter()
            .filter(|dirty| revision_is_newer(dirty.revision, revision))
            .map(|dirty| dirty.chunk)
            .collect();
        if chunks.is_empty() {
            TilemapCollisionInvalidation::None
        } else {
            TilemapCollisionInvalidation::Chunks(chunks)
        }
    }
}

fn revision_is_newer(candidate: u64, observed: u64) -> bool {
    let distance = candidate.wrapping_sub(observed);
    distance != 0 && distance <= u64::MAX / 2
}

#[cfg(test)]
#[path = "../tests/tilemap/collision_dirty/mod.rs"]
mod tests;
