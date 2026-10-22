/// Maximum number of simultaneous touch contacts tracked.
pub const MAX_FINGERS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    None,
    Began,
    Moved,
    Stationary,
    Ended,
    Canceled,
}

#[derive(Debug, Clone, Copy)]
pub struct FingerState {
    pub id: u32,
    pub position: [f32; 2],
    pub delta: [f32; 2],
    pub pressure: f32,
    pub radius: f32,
    pub phase: TouchPhase,
}

impl Default for FingerState {
    fn default() -> Self {
        Self {
            id: 0,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            pressure: 0.0,
            radius: 0.0,
            phase: TouchPhase::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TouchState {
    pub fingers: [FingerState; MAX_FINGERS],
    pub touch_count: u32,
}

impl TouchState {
    pub fn new() -> Self {
        Self {
            fingers: [FingerState::default(); MAX_FINGERS],
            touch_count: 0,
        }
    }

    pub fn begin_frame(&mut self) {
        for finger in &mut self.fingers {
            finger.delta = [0.0, 0.0];
            if finger.phase == TouchPhase::Ended || finger.phase == TouchPhase::Canceled {
                finger.phase = TouchPhase::None;
            } else if finger.phase == TouchPhase::Began || finger.phase == TouchPhase::Moved {
                finger.phase = TouchPhase::Stationary;
            }
        }
    }

    pub fn primary_position(&self) -> [f32; 2] {
        self.fingers
            .iter()
            .find(|finger| {
                matches!(
                    finger.phase,
                    TouchPhase::Began | TouchPhase::Moved | TouchPhase::Stationary
                )
            })
            .map_or([0.0, 0.0], |finger| finger.position)
    }
}

impl Default for TouchState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/raw/touch/mod.rs"]
mod tests;
