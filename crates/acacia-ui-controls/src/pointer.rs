//! Captured pointer gestures shared by trees and dock tabs.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Pressed,
    Dragging,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointerGesture {
    pub phase: Phase,
    pub target: String,
    pub origin: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Press,
    Move,
    Release,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    None,
    Start,
    Move,
    Click,
    Drop,
    Cancel,
}

#[derive(Clone, Copy)]
pub struct Policy {
    pub threshold: f32,
    pub vertical_only: bool,
}

impl Policy {
    pub const TREE: Self = Self {
        threshold: 4.0,
        vertical_only: true,
    };
    pub const DOCK: Self = Self {
        threshold: 5.0,
        vertical_only: false,
    };
}

impl PointerGesture {
    pub fn transition(
        &mut self,
        event: Event,
        target: &str,
        position: [f32; 2],
        drag_enabled: bool,
        policy: Policy,
    ) -> Effect {
        if event == Event::Cancel
            || (event != Event::Press && self.phase != Phase::Idle && self.target != target)
        {
            let had_capture = self.phase != Phase::Idle;
            *self = Self::default();
            return if had_capture {
                Effect::Cancel
            } else {
                Effect::None
            };
        }
        match event {
            Event::Press => {
                let dragging = self.phase == Phase::Dragging;
                *self = Self {
                    phase: Phase::Pressed,
                    target: target.into(),
                    origin: position,
                };
                if dragging {
                    Effect::Cancel
                } else {
                    Effect::None
                }
            }
            Event::Move if self.phase == Phase::Dragging => {
                if drag_enabled {
                    Effect::Move
                } else {
                    *self = Self::default();
                    Effect::Cancel
                }
            }
            Event::Move if self.phase == Phase::Pressed && drag_enabled => {
                let dx = (position[0] - self.origin[0]).abs();
                let dy = (position[1] - self.origin[1]).abs();
                if dy > policy.threshold || (!policy.vertical_only && dx > policy.threshold) {
                    self.phase = Phase::Dragging;
                    Effect::Start
                } else {
                    Effect::None
                }
            }
            Event::Release => {
                let effect = match self.phase {
                    Phase::Idle => Effect::None,
                    Phase::Pressed => Effect::Click,
                    Phase::Dragging if drag_enabled => Effect::Drop,
                    Phase::Dragging => Effect::Cancel,
                };
                *self = Self::default();
                effect
            }
            _ => Effect::None,
        }
    }
}

#[cfg(test)]
#[path = "tests/pointer.rs"]
mod tests;
