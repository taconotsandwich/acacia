use super::*;

impl InputState {
    pub(super) fn record_unpaired_press(&mut self, event: &RawInputEvent) {
        if !matches!(event.value, InputValue::Button(true)) || self.users.owner(event.device_id).is_some() {
            return;
        }
        let Some(device) = self.physical.get(event.device_id) else {
            return;
        };
        let path = self.interner.resolve(event.control.0).unwrap_or_default();
        if crate::raw_control::resolve_control_value(path, &device.raw, &self.interner).button() {
            return;
        }
        let Some(device) = self.device_description(event.device_id) else {
            return;
        };
        let pressed = InputUnpairedDeviceUse {
            device: crate::device::InputDevice::of(self.layouts(), device),
            control: crate::device_control::InputControlPath::from_path(path.to_owned()),
        };
        self.pending_unpaired_device_uses.push(pressed);
    }
}
