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
    updated_before_schedule: bool,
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
            updated_before_schedule: false,
        }
    }

    pub fn update(&mut self) {
        self.update_now();
        self.updated_before_schedule = false;
    }

    pub fn update_before_schedule(&mut self) {
        self.update_now();
        self.updated_before_schedule = true;
    }

    pub fn advance_before_schedule(&mut self, delta: std::time::Duration) {
        self.delta_secs = delta.as_secs_f32();
        self.total_secs += delta.as_secs_f64();
        self.frame_count += 1;
        self.last_instant = clock_now();
        self.updated_before_schedule = true;
    }

    pub fn advance_seconds_before_schedule(&mut self, delta_secs: f32) {
        self.delta_secs = delta_secs;
        self.total_secs += f64::from(delta_secs);
        self.frame_count += 1;
        self.last_instant = clock_now();
        self.updated_before_schedule = true;
    }

    pub fn update_for_schedule(&mut self) {
        if self.updated_before_schedule {
            self.updated_before_schedule = false;
            return;
        }

        self.update_now();
    }

    fn update_now(&mut self) {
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

    #[test]
    fn schedule_update_consumes_host_update_without_resampling() {
        let mut time = Time::new();
        std::thread::sleep(std::time::Duration::from_millis(1));
        time.update_before_schedule();
        let delta = time.delta_secs();
        let total = time.total_secs();
        let frame = time.frame_count();

        std::thread::sleep(std::time::Duration::from_millis(1));
        time.update_for_schedule();

        assert_eq!(time.delta_secs(), delta);
        assert_eq!(time.total_secs(), total);
        assert_eq!(time.frame_count(), frame);
    }

    #[test]
    fn schedule_update_advances_when_host_did_not_update() {
        let mut time = Time::new();
        std::thread::sleep(std::time::Duration::from_millis(1));
        time.update_for_schedule();
        assert_eq!(time.frame_count(), 1);
        assert!(time.delta_secs() > 0.0);
    }

    #[test]
    fn explicit_advance_is_consumed_without_resampling() {
        let mut time = Time::new();
        let delta = std::time::Duration::from_millis(20);

        time.advance_before_schedule(delta);
        time.update_for_schedule();

        assert_eq!(time.delta_secs(), delta.as_secs_f32());
        assert_eq!(time.total_secs(), delta.as_secs_f64());
        assert_eq!(time.frame_count(), 1);
    }

    #[test]
    fn explicit_seconds_advance_preserves_the_canonical_f32_value() {
        let mut time = Time::new();
        let delta_secs = 1.0f32 / 144.0;
        assert!(std::time::Duration::from_secs_f32(delta_secs).as_secs_f32() < delta_secs);

        time.advance_seconds_before_schedule(delta_secs);
        time.update_for_schedule();

        assert_eq!(time.delta_secs(), delta_secs);
        assert_eq!(time.total_secs(), f64::from(delta_secs));
        assert_eq!(time.frame_count(), 1);
    }
}
