use crate::DeviceId;
use crate::hash::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct RebindSuppression {
    pub masks: HashMap<DeviceId, HashSet<String>>,
    pub consumed: HashMap<(DeviceId, String), bool>,
}

impl RebindSuppression {
    pub fn suppress(&mut self, device: DeviceId, path: String) {
        self.consumed.insert((device, path), false);
        self.refresh_masks();
    }

    pub fn refresh_masks(&mut self) {
        self.masks.clear();
        for (device, path) in self.consumed.keys() {
            self.masks
                .entry(*device)
                .or_default()
                .extend(super::controls::mask_paths(path));
        }
    }
}
