use std::sync::Arc;

use super::{AudioDeviceInfo, AudioDeviceKind};

/// A coherent pair of device lists. Changes within one application frame are
/// coalesced from the last reported list to the latest completed enumeration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioDeviceListChange {
    pub previous_generation: u64,
    pub generation: u64,
    pub previous: Arc<[AudioDeviceInfo]>,
    pub current: Arc<[AudioDeviceInfo]>,
}

/// The device's identity is unchanged, but its description, format or default
/// status changed. A duplex device has an independent entry for each direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioDeviceUpdate<'a> {
    pub previous: &'a AudioDeviceInfo,
    pub current: &'a AudioDeviceInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioDefaultDeviceChange<'a> {
    pub previous: Option<&'a str>,
    pub current: Option<&'a str>,
}

fn same_device(left: &AudioDeviceInfo, right: &AudioDeviceInfo) -> bool {
    left.kind == right.kind && left.id == right.id
}

fn default_device(list: &[AudioDeviceInfo], kind: AudioDeviceKind) -> Option<&str> {
    list.iter()
        .find(|device| device.kind == kind && device.is_default)
        .map(|device| device.id.as_str())
}

/// Scripts read each change as an event of this type.
impl acacia_ecs::Event for AudioDeviceListChange {}

impl AudioDeviceListChange {
    pub fn added(&self) -> impl Iterator<Item = &AudioDeviceInfo> {
        self.current
            .iter()
            .filter(|entry| !self.previous.iter().any(|old| same_device(old, entry)))
    }

    pub fn removed(&self) -> impl Iterator<Item = &AudioDeviceInfo> {
        self.previous
            .iter()
            .filter(|entry| !self.current.iter().any(|new| same_device(new, entry)))
    }

    pub fn updated(&self) -> impl Iterator<Item = AudioDeviceUpdate<'_>> {
        self.current.iter().filter_map(|current| {
            let previous = self.previous.iter().find(|old| same_device(old, current))?;
            (previous != current).then_some(AudioDeviceUpdate { previous, current })
        })
    }

    /// `None` means the default did not change. An absent old or new id means
    /// the host did not report a default in that list.
    pub fn default_change(&self, kind: AudioDeviceKind) -> Option<AudioDefaultDeviceChange<'_>> {
        let previous = default_device(&self.previous, kind);
        let current = default_device(&self.current, kind);
        (previous != current).then_some(AudioDefaultDeviceChange { previous, current })
    }
}
