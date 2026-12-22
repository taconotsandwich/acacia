use crate::InputDeviceId;
use crate::hash::{HashMap, HashSet};
use crate::ui_bridge::UICapturedControls;

#[derive(Default)]
pub(crate) struct RebindSuppression {
    pub masks: HashMap<InputDeviceId, HashSet<String>>,
    pub consumed: HashMap<(InputDeviceId, String), bool>,
    /// What the UI must not show of the latest poll.
    pub captured: UICapturedControls,
}

impl RebindSuppression {
    /// Starts a poll: what was captured before it and never let go is held
    /// into it.
    pub fn begin_poll(&mut self) {
        self.captured.pressed.clear();
        self.captured.held.clear();
        self.captured.held.extend(
            self.consumed
                .iter()
                .filter(|(_, released)| !**released)
                .map(|((_, path), _)| path.clone()),
        );
    }

    pub fn suppress(&mut self, device: InputDeviceId, path: String) {
        self.captured.pressed.insert(path.clone());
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
