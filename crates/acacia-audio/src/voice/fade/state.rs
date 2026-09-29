use super::FadeShape;

#[derive(Debug, Clone)]
pub struct FadeState {
    pub current: f32,
    pub target: f32,
    pub active: bool,
    pub shape: FadeShape,
    start: f32,
    elapsed: u32,
    duration: u32,
}

impl FadeState {
    pub(crate) fn initial_values(&self) -> Option<(f32, f32, u32, FadeShape)> {
        (self.elapsed == 0).then_some((self.start, self.target, self.duration, self.shape))
    }
    pub fn new_fade_in(duration_samples: u32, shape: FadeShape) -> Self {
        Self::new_transition(0.0, 1.0, duration_samples, shape)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn new_fade_out(duration_samples: u32, shape: FadeShape) -> Self {
        Self::new_transition(1.0, 0.0, duration_samples, shape)
    }

    pub fn new_transition(
        current: f32,
        target: f32,
        duration_samples: u32,
        shape: FadeShape,
    ) -> Self {
        Self {
            current: if duration_samples == 0 {
                target
            } else {
                current
            },
            target,
            active: duration_samples != 0 && current != target,
            shape,
            start: current,
            elapsed: 0,
            duration: duration_samples,
        }
    }

    pub fn new_instant(value: f32) -> Self {
        Self::new_transition(value, value, 0, FadeShape::Linear)
    }

    pub fn advance(&mut self) -> f32 {
        self.advance_frames(1)
    }

    pub(crate) fn advance_frames(&mut self, frames: u32) -> f32 {
        if !self.active {
            return self.current;
        }
        self.elapsed = self.elapsed.saturating_add(frames);
        if self.elapsed >= self.duration {
            self.current = self.target;
            self.active = false;
            return self.current;
        }
        let t = self.elapsed as f32 / self.duration as f32;
        let weight = self.shape.sample(t);
        self.current = self.start + (self.target - self.start) * weight;
        self.current
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_complete(&self) -> bool {
        !self.active
    }

    pub(crate) fn remaining_samples(&self) -> u32 {
        if self.active {
            self.duration.saturating_sub(self.elapsed)
        } else {
            0
        }
    }
}
