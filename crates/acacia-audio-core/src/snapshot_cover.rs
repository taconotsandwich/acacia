/// How snapshot layers mix one value, laid from the highest down. Each layer
/// takes its weight out of what the layers above it left, so a falling layer
/// under a rising one sums to a straight crossfade, and what no layer covers
/// keeps the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotCover {
    sum: f32,
    remaining: f32,
}

impl Default for SnapshotCover {
    fn default() -> Self {
        Self {
            sum: 0.0,
            remaining: 1.0,
        }
    }
}

impl SnapshotCover {
    /// Lay the next layer down. False once nothing below it shows through.
    pub fn lay(&mut self, value: f32, weight: f32) -> bool {
        let share = weight.min(self.remaining);
        self.sum += value * share;
        self.remaining -= share;
        self.remaining > 0.0
    }

    /// The mixed value, `base` showing through what the layers leave.
    pub fn over(&self, base: f32) -> f32 {
        self.sum + base * self.remaining
    }

    /// How much of the base the layers replace.
    pub fn covered(&self) -> f32 {
        1.0 - self.remaining
    }
}

#[cfg(test)]
#[path = "tests/snapshot_cover.rs"]
mod tests;
