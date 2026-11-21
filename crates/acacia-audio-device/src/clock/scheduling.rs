use super::BeatClock;
pub use acacia_audio_mixer::clock::scheduling::{BeatNotice, Quantization};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatTracker {
    inner: acacia_audio_mixer::clock::scheduling::tracker::BeatTracker<
        crate::control_host::DeviceHost,
    >,
}
impl BeatTracker {
    pub fn new() -> Self {
        Self {
            inner: acacia_audio_mixer::clock::scheduling::tracker::BeatTracker::new(),
        }
    }
    pub fn dropped_notices(&self) -> u64 {
        self.inner.dropped_notices()
    }
    pub fn poll(&mut self, clock: &BeatClock) -> impl Iterator<Item = BeatNotice> + use<> {
        self.inner.poll(clock)
    }
}
impl Default for BeatTracker {
    fn default() -> Self {
        Self::new()
    }
}
