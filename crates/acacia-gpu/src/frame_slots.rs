use crate::GpuError;

/// A few copies of what the CPU rewrites every frame -- buffers, and the bind
/// groups over them -- so that each frame writes a copy the GPU is done with.
///
/// A write to a buffer no submission still uses lands in its memory in place
/// when that memory is host-visible. A write to one a frame in flight still
/// reads is staged and copied behind that frame instead. Handing each frame a
/// copy no earlier frame still reads keeps its writes on the first path.
pub struct FrameSlots<T> {
    slots: Vec<T>,
    current: usize,
    limit: usize,
}

impl<T> FrameSlots<T> {
    /// Starts with `first`, and makes more copies as frames find every one
    /// busy, up to `limit` of them.
    pub fn new(first: T, limit: usize) -> Self {
        Self {
            slots: vec![first],
            current: 0,
            limit: limit.max(1),
        }
    }

    /// Picks the slot the next frame writes and returns its index. An index
    /// names the same slot for as long as this lives, so a caller can keep one
    /// bind group per index.
    ///
    /// The current slot is kept while it is idle, because it already holds what
    /// the last frame wrote. Otherwise an idle slot is taken, and failing that a
    /// new one is made. With `limit` slots all busy the current one is kept: its
    /// writes then wait for the GPU, which is slower but still correct. A backend
    /// that does not track buffer use reports every buffer busy, so there the
    /// slots grow to the limit and the last one is kept.
    pub fn advance(
        &mut self,
        mut idle: impl FnMut(&T) -> Result<bool, GpuError>,
        create: impl FnOnce() -> Result<T, GpuError>,
    ) -> Result<usize, GpuError> {
        let count = self.slots.len();
        for step in 0..count {
            let index = (self.current + step) % count;
            if idle(&self.slots[index])? {
                self.current = index;
                return Ok(index);
            }
        }
        if count < self.limit {
            self.slots.push(create()?);
            self.current = count;
        }
        Ok(self.current)
    }

    /// The slot the current frame writes.
    pub fn current(&self) -> &T {
        &self.slots[self.current]
    }

    pub fn current_mut(&mut self) -> &mut T {
        &mut self.slots[self.current]
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.slots.iter()
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.slots.iter_mut()
    }
}

#[cfg(test)]
#[path = "tests/frame_slots/mod.rs"]
mod tests;
