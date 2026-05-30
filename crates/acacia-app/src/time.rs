use acacia_ecs::Resource;

type ClockInstant = std::time::Instant;

fn seconds_since(now: ClockInstant, earlier: ClockInstant) -> f64 {
    now.duration_since(earlier).as_secs_f64()
}

pub struct Time {
    delta_secs: f32,
    total_secs: f64,
    frame_count: u64,
    first_instant: ClockInstant,
    last_instant: ClockInstant,
}

impl Time {
    pub fn new() -> Self {
        let now = ClockInstant::now();
        Self {
            delta_secs: 0.0,
            total_secs: 0.0,
            frame_count: 0,
            first_instant: now,
            last_instant: now,
        }
    }

    pub fn update(&mut self) {
        let now = ClockInstant::now();
        self.delta_secs = seconds_since(now, self.last_instant) as f32;
        self.total_secs = seconds_since(now, self.first_instant);
        self.frame_count += 1;
        self.last_instant = now;
    }

    pub fn delta_secs(&self) -> f32 {
        self.delta_secs
    }

    pub fn total_secs(&self) -> f64 {
        self.total_secs
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
}

impl Default for Time {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for Time {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_starts_at_zero() {
        let time = Time::new();
        assert_eq!(time.delta_secs(), 0.0);
        assert_eq!(time.total_secs(), 0.0);
        assert_eq!(time.frame_count(), 0);
    }

    #[test]
    fn update_advances_frame_count() {
        let mut time = Time::new();
        time.update();
        assert_eq!(time.frame_count(), 1);
        time.update();
        assert_eq!(time.frame_count(), 2);
    }

    #[test]
    fn update_sets_nonnegative_delta() {
        let mut time = Time::new();
        std::thread::sleep(std::time::Duration::from_millis(1));
        time.update();
        assert!(time.delta_secs() >= 0.0);
    }

    #[test]
    fn total_secs_advances() {
        let mut time = Time::new();
        std::thread::sleep(std::time::Duration::from_millis(1));
        time.update();
        assert!(time.total_secs() > 0.0);
    }
}
