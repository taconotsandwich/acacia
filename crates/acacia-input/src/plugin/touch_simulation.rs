use super::*;

impl InputResource {
    pub(super) fn simulate_mouse_touch(&mut self) {
        if self.simulate_touch {
            self.scratch.synthetic_events.clear();
            for event in &self.scratch.events {
                let touch_device = event.device_id;
                match event.control_path.as_str() {
                    "Mouse/Position" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Position".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/Delta" => {
                        if let ActionValue::Vector2(v) = &event.value {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Delta".to_string(),
                                value: ActionValue::Vector2(*v),
                            });
                        }
                    }
                    "Mouse/LeftButton" => match &event.value {
                        ActionValue::Bool(true) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(1.0), // Began
                            });
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Pressure".to_string(),
                                value: ActionValue::Axis(1.0),
                            });
                        }
                        ActionValue::Bool(false) => {
                            self.scratch.synthetic_events.push(RawInputEvent {
                                device_id: touch_device,
                                control_path: "TouchScreen/Finger0/Phase".to_string(),
                                value: ActionValue::Axis(4.0), // Ended
                            });
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            self.scratch
                .events
                .append(&mut self.scratch.synthetic_events);
        }
    }
}
