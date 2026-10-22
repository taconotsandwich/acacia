use super::InputResource;
use crate::provider::InputProvider;

impl InputResource {
    /// Pairs each unowned device that reports a platform user to the first user
    /// holding another device of that platform user. Devices a user released
    /// stay unpaired until they are paired again or reconnect.
    pub(super) fn pair_platform_user_devices(&mut self) {
        let devices = self.providers.devices();
        for device in devices {
            let Some(platform_user) = device.platform_user else {
                continue;
            };
            if self.users.owner(device.id).is_some() || self.users.is_released(device.id) {
                continue;
            }
            let holder = self.users.iter().find_map(|(user, state)| {
                devices
                    .iter()
                    .any(|other| {
                        other.platform_user == Some(platform_user)
                            && state.paired_devices.contains(&other.id)
                    })
                    .then_some(user)
            });
            if let Some(holder) = holder {
                self.users
                    .pair(holder, device.id)
                    .expect("a user holding a device is valid");
            }
        }
    }
}
