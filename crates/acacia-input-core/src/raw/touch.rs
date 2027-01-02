use crate::pointer::PointerId;

/// Maximum number of simultaneous touch contacts tracked.
pub const MAX_FINGERS: usize = 10;

/// Where a contact is in its life. A slot with no contact has no phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TouchPhase {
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

/// The phase a `Finger<n>/Phase` control value names: 1 to 5 for `Began`
/// through `Canceled`, anything else no contact.
pub fn phase_from_control(value: f32) -> Option<TouchPhase> {
    match value as i32 {
        1 => Some(TouchPhase::Began),
        2 => Some(TouchPhase::Moved),
        3 => Some(TouchPhase::Stationary),
        4 => Some(TouchPhase::Ended),
        5 => Some(TouchPhase::Canceled),
        _ => None,
    }
}

/// The `Finger<n>/Phase` control value of `phase`, 0 for no contact; the
/// inverse of [`phase_from_control`].
pub fn phase_control_value(phase: Option<TouchPhase>) -> f32 {
    match phase {
        None => 0.0,
        Some(TouchPhase::Began) => 1.0,
        Some(TouchPhase::Moved) => 2.0,
        Some(TouchPhase::Stationary) => 3.0,
        Some(TouchPhase::Ended) => 4.0,
        Some(TouchPhase::Canceled) => 5.0,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Touch {
    pub id: u32,
    pub position: [f32; 2],
    pub delta: [f32; 2],
    pub pressure: f32,
    pub radius: f32,
    /// `None` while the slot holds no contact.
    pub phase: Option<TouchPhase>,
}

impl Touch {
    /// The finger's pointer. A window numbers its touches from 1, after the
    /// mouse cursor.
    pub fn pointer(&self) -> PointerId {
        PointerId(u64::from(self.id) + 1)
    }
}

impl Default for Touch {
    fn default() -> Self {
        Self {
            id: 0,
            position: [0.0, 0.0],
            delta: [0.0, 0.0],
            pressure: 0.0,
            radius: 0.0,
            phase: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TouchState {
    pub fingers: [Touch; MAX_FINGERS],
    pub touch_count: u32,
    contact_order: [usize; MAX_FINGERS],
}

impl TouchState {
    pub fn new() -> Self {
        Self {
            fingers: [Touch::default(); MAX_FINGERS],
            touch_count: 0,
            contact_order: core::array::from_fn(|slot| slot),
        }
    }

    pub fn begin_frame(&mut self) {
        for finger in &mut self.fingers {
            finger.delta = [0.0, 0.0];
            match finger.phase {
                Some(TouchPhase::Ended | TouchPhase::Canceled) => finger.phase = None,
                Some(TouchPhase::Began | TouchPhase::Moved) => finger.phase = Some(TouchPhase::Stationary),
                Some(TouchPhase::Stationary) | None => {}
            }
        }
    }

    /// Active contacts in the order they began, independent of reused slots.
    pub fn active_touches(&self) -> impl Iterator<Item = &Touch> {
        self.contact_order.iter().filter_map(|&slot| {
            let finger = &self.fingers[slot];
            finger.phase.is_some_and(TouchPhase::is_active).then_some(finger)
        })
    }

    /// Updates a contact slot; an out-of-range slot is ignored.
    /// Updates a contact slot's phase, `None` to free it.
    pub fn set_phase(&mut self, slot: usize, phase: Option<TouchPhase>) {
        let Some(finger) = self.fingers.get_mut(slot) else {
            return;
        };
        let active = |phase: Option<TouchPhase>| phase.is_some_and(TouchPhase::is_active);
        if !active(finger.phase) && active(phase) {
            let position = self
                .contact_order
                .iter()
                .position(|&index| index == slot)
                .expect("each finger slot occurs once");
            self.contact_order[position..].rotate_left(1);
        }
        finger.id = slot as u32;
        finger.phase = phase;
        if phase == Some(TouchPhase::Began) {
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
