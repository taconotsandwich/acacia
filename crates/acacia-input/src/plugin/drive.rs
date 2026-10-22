use super::*;

const VIRTUAL_KEYBOARD: DeviceId = DeviceId(u32::MAX);
const VIRTUAL_MOUSE: DeviceId = DeviceId(u32::MAX - 1);

impl InputResource {
    pub fn drive_keyboard_held<S: AsRef<str>>(&mut self, keys: &[S]) {
        self.register_virtual_inputs();
        self.raw_state.keyboard.begin_frame();
        self.physical
            .get_mut(VIRTUAL_KEYBOARD)
            .expect("virtual source is registered")
            .raw
            .keyboard
            .begin_frame();
        self.drive_buttons(VIRTUAL_KEYBOARD, "Keyboard", keys);
    }

    pub fn drive_pointer<S: AsRef<str>>(&mut self, position: [f32; 2], buttons: &[S]) {
        self.register_virtual_inputs();
        let previous = self
            .physical
            .get(VIRTUAL_MOUSE)
            .expect("virtual source is registered")
            .raw
            .mouse
            .position;
        self.raw_state.mouse.begin_frame();
        self.physical
            .get_mut(VIRTUAL_MOUSE)
            .expect("virtual source is registered")
            .raw
            .mouse
            .begin_frame();
        for (path, value) in [
            ("Mouse/Position", position),
            (
                "Mouse/Delta",
                [position[0] - previous[0], position[1] - previous[1]],
            ),
        ] {
            let control = ControlId(self.interner.intern(path));
            self.physical.process(
                &RawInputEvent {
                    device_id: VIRTUAL_MOUSE,
                    control,
                    value: ActionValue::Vector2(value),
                },
                &self.interner,
            );
            self.physical.aggregate(&mut self.raw_state, &self.interner);
        }
        self.drive_buttons(VIRTUAL_MOUSE, "Mouse", buttons);
    }

    fn register_virtual_inputs(&mut self) {
        for (id, layout) in [(VIRTUAL_KEYBOARD, "Keyboard"), (VIRTUAL_MOUSE, "Mouse")] {
            if self.physical.register_virtual(id, layout) {
                #[cfg(feature = "action-maps")]
                self.physical.set_usages(
                    id,
                    crate::devices::usage_controls(&self.layouts, layout, |_| None),
                );
            }
        }
    }

    fn drive_buttons<S: AsRef<str>>(&mut self, device: DeviceId, layout: &str, buttons: &[S]) {
        self.scratch.drive_desired_control_ids.clear();
        self.scratch
            .drive_desired_control_ids
            .extend(buttons.iter().map(|button| {
                ControlId(
                    self.interner
                        .intern(&format!("{layout}/{}", button.as_ref())),
                )
            }));
        self.scratch
            .drive_desired_control_ids
            .sort_by_key(|id| id.0);
        self.scratch.drive_desired_control_ids.dedup();
        self.scratch.drive_release_control_ids.clear();
        self.scratch.drive_release_control_ids.extend(
            self.physical
                .get(device)
                .expect("virtual source is registered")
                .raw_buttons(layout)
                .iter()
                .filter(|id| !self.scratch.drive_desired_control_ids.contains(id))
                .copied(),
        );
        for control in self.scratch.drive_release_control_ids.drain(..) {
            self.physical.process(
                &RawInputEvent {
                    device_id: device,
                    control,
                    value: ActionValue::Bool(false),
                },
                &self.interner,
            );
            self.physical.aggregate(&mut self.raw_state, &self.interner);
        }
        for control in self.scratch.drive_desired_control_ids.drain(..) {
            if !self
                .physical
                .get(device)
                .expect("virtual source is registered")
                .raw_buttons(layout)
                .contains(&control)
            {
                self.physical.process(
                    &RawInputEvent {
                        device_id: device,
                        control,
                        value: ActionValue::Bool(true),
                    },
                    &self.interner,
                );
                self.physical.aggregate(&mut self.raw_state, &self.interner);
            }
        }
    }
}
