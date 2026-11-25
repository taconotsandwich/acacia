use super::Placement;
use std::sync::{Arc, OnceLock};

const CHUNK_SIZE: usize = 32;

#[derive(Clone, Debug, Default)]
pub(crate) struct Placements {
    tail: Option<Arc<Chunk>>,
    // Derived arrays belong to this composition, never to structural prefixes.
    flat: OnceLock<Arc<[Placement]>>,
}

#[derive(Debug)]
struct Chunk {
    previous: Option<Arc<Chunk>>,
    entries: Arc<[Placement]>,
    len: usize,
}

impl Placements {
    pub fn len(&self) -> usize {
        self.tail.as_ref().map_or(0, |chunk| chunk.len)
    }

    pub fn append(&self, placement: Placement) -> Self {
        let (previous, mut entries) = match &self.tail {
            Some(tail) if tail.entries.len() < CHUNK_SIZE => {
                let mut entries = Vec::with_capacity(tail.entries.len() + 1);
                entries.extend(tail.entries.iter().cloned());
                (tail.previous.clone(), entries)
            }
            _ => (self.tail.clone(), Vec::with_capacity(1)),
        };
        entries.push(placement);
        Self {
            tail: Some(Arc::new(Chunk {
                previous,
                entries: entries.into(),
                len: self.len() + 1,
            })),
            flat: OnceLock::new(),
        }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Placement> {
        let Some(tail) = &self.tail else {
            return [].iter();
        };
        if tail.previous.is_none() {
            return tail.entries.iter();
        }
        self.flat
            .get_or_init(|| {
                let mut entries = Vec::with_capacity(tail.len);
                let mut chunk = Some(tail.as_ref());
                while let Some(current) = chunk {
                    entries.extend(current.entries.iter().rev().cloned());
                    chunk = current.previous.as_deref();
                }
                entries.reverse();
                entries.into()
            })
            .iter()
    }
}

impl From<Vec<Placement>> for Placements {
    fn from(entries: Vec<Placement>) -> Self {
        if entries.is_empty() {
            return Self::default();
        }
        Self {
            tail: Some(Arc::new(Chunk {
                previous: None,
                len: entries.len(),
                entries: entries.into(),
            })),
            flat: OnceLock::new(),
        }
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        // Long generated compositions must not recursively drop their prefix.
        let mut previous = self.previous.take();
        while let Some(chunk) = previous {
            match Arc::try_unwrap(chunk) {
                Ok(mut chunk) => previous = chunk.previous.take(),
                Err(_) => break,
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/clip/placements.rs"]
mod tests;
