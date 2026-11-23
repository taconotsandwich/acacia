#[cfg(feature = "ffi")]
impl crate::AudioEvents {
    /// Device payloads in the last nonempty-capacity ABI poll remain readable
    /// until the next poll. Retaining the snapshots isolates reads from hotplug.
    pub(crate) fn begin_device_change_poll(&mut self) {
        self.notices.polled_device_changes.clear();
    }

    pub(crate) fn retain_polled_device_change(
        &mut self,
        change: acacia_audio_device::AudioDeviceListChange,
    ) -> u32 {
        assert!(
            self.notices.polled_device_changes.len()
                < acacia_audio_mixer::clock::scheduling::MAX_PENDING_NOTICES
        );
        let index = self.notices.polled_device_changes.len() as u32;
        self.notices.polled_device_changes.push(change);
        index
    }

    pub(crate) fn polled_device_change(
        &self,
        index: u32,
    ) -> Option<&acacia_audio_device::AudioDeviceListChange> {
        self.notices.polled_device_changes.get(index as usize)
    }
}
