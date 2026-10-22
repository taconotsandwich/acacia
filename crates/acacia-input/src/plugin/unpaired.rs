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
        if crate::mapping::resolve_control_value(&event.control_path, &device.raw, &self.interner)
            .as_bool()
        {
            return;
        }
        let control = ControlId(self.interner.intern(&event.control_path));
        self.pending_unpaired_device_uses
            .push(InputUnpairedDeviceUse {
                device: event.device_id,
                control,
            });
    }
}
