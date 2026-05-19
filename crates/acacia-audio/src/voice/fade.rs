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
mod tests {
    use super::*;

    #[test]
    fn fade_in_starts_at_zero() {
        let fade = FadeState::new_fade_in(480);
        assert_eq!(fade.current, 0.0);
        assert!(fade.active);
    }

    #[test]
    fn fade_in_progresses() {
        let mut fade = FadeState::new_fade_in(100);
        for _ in 0..50 {
            fade.advance();
        }
        assert!((fade.current - 0.5).abs() < 0.02);
        assert!(fade.active);
    }

    #[test]
    fn fade_in_completes() {
        let mut fade = FadeState::new_fade_in(100);
        for _ in 0..101 {
            fade.advance();
        }
        assert_eq!(fade.current, 1.0);
        assert!(fade.is_complete());
    }

    #[test]
    fn fade_out_starts_at_one() {
        let fade = FadeState::new_fade_out(480);
        assert_eq!(fade.current, 1.0);
        assert!(fade.active);
    }

    #[test]
    fn fade_out_progresses() {
        let mut fade = FadeState::new_fade_out(100);
        for _ in 0..50 {
            fade.advance();
        }
        assert!((fade.current - 0.5).abs() < 0.02);
    }

    #[test]
    fn fade_out_completes() {
        let mut fade = FadeState::new_fade_out(100);
        for _ in 0..101 {
            fade.advance();
        }
        assert_eq!(fade.current, 0.0);
        assert!(fade.is_complete());
    }

    #[test]
    fn instant_fade_is_complete() {
        let fade = FadeState::new_instant(0.75);
        assert_eq!(fade.current, 0.75);
        assert!(fade.is_complete());
    }

    #[test]
    fn instant_fade_advance_is_stable() {
        let mut fade = FadeState::new_instant(1.0);
        let val = fade.advance();
        assert_eq!(val, 1.0);
        assert!(fade.is_complete());
    }

    #[test]
    fn zero_duration_fade_in_is_instant() {
        let fade = FadeState::new_fade_in(0);
        assert_eq!(fade.current, 1.0);
        assert!(fade.is_complete());
    }

    #[test]
    fn zero_duration_fade_out_is_instant() {
        let fade = FadeState::new_fade_out(0);
        assert_eq!(fade.current, 0.0);
        assert!(fade.is_complete());
    }
}
