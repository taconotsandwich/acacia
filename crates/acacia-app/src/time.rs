use acacia_ecs::Resource;

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct ClockInstant(f64);

#[cfg(not(target_arch = "wasm32"))]
type ClockInstant = std::time::Instant;

fn clock_now() -> ClockInstant {
    ClockInstant::now()
}

#[cfg(not(target_arch = "wasm32"))]
fn seconds_since(now: ClockInstant, earlier: ClockInstant) -> f64 {
    now.duration_since(earlier).as_secs_f64()
}

#[cfg(target_arch = "wasm32")]
fn seconds_since(now: ClockInstant, earlier: ClockInstant) -> f64 {
    (now.0 - earlier.0).max(0.0)
}

#[cfg(target_arch = "wasm32")]
impl ClockInstant {
    fn now() -> Self {
        let window = web_sys::window().expect("browser window is unavailable for Acacia time");
        let performance = window
            .performance()
            .expect("browser performance clock is unavailable for Acacia time");
        Self(performance.now() / 1_000.0)
    }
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
        let now = clock_now();
        Self {
            delta_secs: 0.0,
            total_secs: 0.0,
            frame_count: 0,
            first_instant: now,
            last_instant: now,
        }
    }

    pub fn update(&mut self) {
        let now = clock_now();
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
