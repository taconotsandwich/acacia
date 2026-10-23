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

impl TouchPhase {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Began | Self::Moved | Self::Stationary)
    }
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
    contact_order: [usize; MAX_FINGERS],
}

impl TouchState {
    pub fn new() -> Self {
        Self {
            fingers: [FingerState::default(); MAX_FINGERS],
            touch_count: 0,
            contact_order: core::array::from_fn(|slot| slot),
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

    /// Active contacts in the order they began, independent of reused slots.
    pub fn active_touches(&self) -> impl Iterator<Item = &FingerState> {
        self.contact_order.iter().filter_map(|&slot| {
            let finger = &self.fingers[slot];
            finger.phase.is_active().then_some(finger)
        })
    }

    /// Updates a contact slot; an out-of-range slot is ignored.
    pub fn set_phase(&mut self, slot: usize, phase: TouchPhase) {
        let Some(finger) = self.fingers.get_mut(slot) else {
            return;
        };
        if !finger.phase.is_active() && phase.is_active() {
            let position = self
                .contact_order
                .iter()
                .position(|&index| index == slot)
                .expect("each finger slot occurs once");
            self.contact_order[position..].rotate_left(1);
        }
        finger.id = slot as u32;
        finger.phase = phase;
        if phase == TouchPhase::Began {
            finger.delta = [0.0; 2];
        }
        self.touch_count = self.active_touches().count() as u32;
    }

    pub fn primary_position(&self) -> [f32; 2] {
        self.active_touches()
            .next()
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
