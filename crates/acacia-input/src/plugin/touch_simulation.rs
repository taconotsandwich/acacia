use super::*;

impl InputResource {
    pub(super) fn simulate_mouse_touch(&mut self) {
        if self.simulate_touch {
            self.scratch.synthetic_events.clear();
            for event in &self.scratch.events {
                let path = self.interner.resolve(event.control.0).unwrap_or_default();
                let touches = match (path, &event.value) {
                    ("Mouse/Position", ActionValue::Vector2(v)) => [
                        Some(("TouchScreen/Finger0/Position", ActionValue::Vector2(*v))),
                        None,
                    ],
                    ("Mouse/Delta", ActionValue::Vector2(v)) => [
                        Some(("TouchScreen/Finger0/Delta", ActionValue::Vector2(*v))),
                        None,
                    ],
                    ("Mouse/LeftButton", ActionValue::Bool(true)) => [
                        // Began
                        Some(("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0))),
                        Some(("TouchScreen/Finger0/Pressure", ActionValue::Axis(1.0))),
                    ],
                    ("Mouse/LeftButton", ActionValue::Bool(false)) => [
                        // Ended
                        Some(("TouchScreen/Finger0/Phase", ActionValue::Axis(4.0))),
                        None,
                    ],
                    _ => [None, None],
                };
                for (path, value) in touches.into_iter().flatten() {
                    self.scratch.synthetic_events.push(RawInputEvent {
                        device_id: event.device_id,
                        control: ControlId(self.interner.intern(path)),
                        value,
                    });
                }
            }
            self.scratch
                .events
                .append(&mut self.scratch.synthetic_events);
        }
    }
}
