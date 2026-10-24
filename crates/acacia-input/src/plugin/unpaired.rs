use super::*;

impl InputResource {
    pub(super) fn record_unpaired_press(&mut self, event: &RawInputEvent) {
        if !matches!(event.value, ActionValue::Bool(true))
            || self.users.owner(event.device_id).is_some()
        {
            return;
        }
        let Some(device) = self.physical.get(event.device_id) else {
            return;
        };
        let path = self.interner.resolve(event.control.0).unwrap_or_default();
        if crate::raw_control::resolve_control_value(path, &device.raw, &self.interner).as_bool() {
            return;
        }
        self.pending_unpaired_device_uses
            .push(InputUnpairedDeviceUse {
                device: event.device_id,
                control: event.control,
            });
    }
}
