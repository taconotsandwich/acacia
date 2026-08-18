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
        if self.touch_count > 0 {
            self.fingers[0].position
        } else {
            [0.0, 0.0]
        }
    }
}

impl Default for TouchState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_has_no_touches() {
        let state = TouchState::new();
        assert_eq!(state.touch_count, 0);
        for finger in &state.fingers {
            assert_eq!(finger.phase, TouchPhase::None);
            assert_eq!(finger.position, [0.0, 0.0]);
            assert_eq!(finger.delta, [0.0, 0.0]);
            assert_eq!(finger.pressure, 0.0);
            assert_eq!(finger.radius, 0.0);
            assert_eq!(finger.id, 0);
        }
    }

    #[test]
    fn default_impl_matches_new() {
        let a = TouchState::new();
        let b = TouchState::default();
        assert_eq!(a.touch_count, b.touch_count);
        assert_eq!(a.fingers[0].phase, b.fingers[0].phase);
    }

    #[test]
    fn begin_frame_clears_delta() {
        let mut state = TouchState::new();
        state.fingers[0].delta = [5.0, 3.0];
        state.fingers[0].phase = TouchPhase::Stationary;
        state.begin_frame();
        assert_eq!(state.fingers[0].delta, [0.0, 0.0]);
    }

    #[test]
    fn begin_frame_transitions_ended_to_none() {
        let mut state = TouchState::new();
        state.fingers[0].phase = TouchPhase::Ended;
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::None);
    }

    #[test]
    fn begin_frame_transitions_canceled_to_none() {
        let mut state = TouchState::new();
        state.fingers[0].phase = TouchPhase::Canceled;
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::None);
    }

    #[test]
    fn begin_frame_transitions_began_to_stationary() {
        let mut state = TouchState::new();
        state.fingers[0].phase = TouchPhase::Began;
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::Stationary);
    }

    #[test]
    fn begin_frame_transitions_moved_to_stationary() {
        let mut state = TouchState::new();
        state.fingers[0].phase = TouchPhase::Moved;
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::Stationary);
    }

    #[test]
    fn begin_frame_keeps_stationary_as_stationary() {
        let mut state = TouchState::new();
        state.fingers[0].phase = TouchPhase::Stationary;
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::Stationary);
    }

    #[test]
    fn begin_frame_keeps_none_as_none() {
        let mut state = TouchState::new();
        state.begin_frame();
        assert_eq!(state.fingers[0].phase, TouchPhase::None);
    }

    #[test]
    fn primary_position_returns_finger0_when_touching() {
        let mut state = TouchState::new();
        state.touch_count = 1;
        state.fingers[0].position = [100.0, 200.0];
        assert_eq!(state.primary_position(), [100.0, 200.0]);
    }

    #[test]
    fn primary_position_returns_zero_when_no_touches() {
        let state = TouchState::new();
        assert_eq!(state.primary_position(), [0.0, 0.0]);
    }

    #[test]
    fn begin_frame_affects_all_fingers() {
        let mut state = TouchState::new();
        for i in 0..MAX_FINGERS {
            state.fingers[i].phase = TouchPhase::Began;
            state.fingers[i].delta = [1.0, 2.0];
        }
        state.begin_frame();
        for i in 0..MAX_FINGERS {
            assert_eq!(state.fingers[i].phase, TouchPhase::Stationary);
            assert_eq!(state.fingers[i].delta, [0.0, 0.0]);
        }
    }

    #[test]
    fn finger_state_default_has_zero_values() {
        let finger = FingerState::default();
        assert_eq!(finger.id, 0);
        assert_eq!(finger.position, [0.0, 0.0]);
        assert_eq!(finger.delta, [0.0, 0.0]);
        assert_eq!(finger.pressure, 0.0);
        assert_eq!(finger.radius, 0.0);
        assert_eq!(finger.phase, TouchPhase::None);
    }
}
