/// State for a linear gain fade (in, out, or instant).
#[derive(Debug, Clone)]
pub struct FadeState {
    pub current: f32,
    pub target: f32,
    /// Change per sample (positive for fade-in, negative for fade-out).
    pub rate: f32,
    pub active: bool,
}

impl FadeState {
    /// Create a fade-in from 0.0 to 1.0 over `duration_samples` samples.
    pub fn new_fade_in(duration_samples: u32) -> Self {
        if duration_samples == 0 {
            return Self::new_instant(1.0);
        }
        Self {
            current: 0.0,
            target: 1.0,
            rate: 1.0 / duration_samples as f32,
            active: true,
        }
    }

    /// Create a fade-out from 1.0 to 0.0 over `duration_samples` samples.
    pub fn new_fade_out(duration_samples: u32) -> Self {
        if duration_samples == 0 {
            return Self::new_instant(0.0);
        }
        Self {
            current: 1.0,
            target: 0.0,
            rate: -1.0 / duration_samples as f32,
            active: true,
        }
    }

    /// Instant jump to a target value.
    pub fn new_instant(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            rate: 0.0,
            active: false,
        }
    }

    /// Advance one sample. Returns the current gain value.
    pub fn advance(&mut self) -> f32 {
        if !self.active {
            return self.current;
        }
        self.current += self.rate;
        // Clamp toward target once we've crossed or reached it
        let reached = if self.rate > 0.0 {
            self.current >= self.target
        } else {
            self.current <= self.target
        };
        if reached {
            self.current = self.target;
            self.active = false;
        }
        self.current
    }

    pub fn is_complete(&self) -> bool {
        !self.active
    }
}

#[cfg(test)]
#[path = "../tests/voice/fade/mod.rs"]
mod tests;
