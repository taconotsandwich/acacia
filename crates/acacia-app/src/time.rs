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
#[path = "tests/time/mod.rs"]
mod tests;
