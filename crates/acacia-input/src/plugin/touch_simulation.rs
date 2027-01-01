use super::*;

impl InputState {
    pub(super) fn simulate_mouse_touch(&mut self) {
        if self.simulate_touch {
            self.scratch.synthetic_events.clear();
            for event in &self.scratch.events {
                let path = self.interner.resolve(event.control.0).unwrap_or_default();
                let touches = match (path, &event.value) {
                    ("Mouse/Position", InputValue::Vector2(v)) => {
                        [Some(("TouchScreen/Finger0/Position", InputValue::Vector2(*v))), None]
                    }
                    ("Mouse/Delta", InputValue::Vector2(v)) => {
                        [Some(("TouchScreen/Finger0/Delta", InputValue::Vector2(*v))), None]
                    }
                    ("Mouse/LeftButton", InputValue::Button(true)) => [
                        // Began
                        Some(("TouchScreen/Finger0/Phase", InputValue::Axis(1.0))),
                        Some(("TouchScreen/Finger0/Pressure", InputValue::Axis(1.0))),
                    ],
                    ("Mouse/LeftButton", InputValue::Button(false)) => [
                        // Ended
                        Some(("TouchScreen/Finger0/Phase", InputValue::Axis(4.0))),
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
            self.scratch.events.append(&mut self.scratch.synthetic_events);
        }
    }
}
