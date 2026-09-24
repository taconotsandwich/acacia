use super::instance::AudioEventId;
use crate::AudioInputPermission;
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum AudioNotice {
    Marker {
        event: AudioEventId,
        marker: u32,
        dsp_sample: u64,
    },
    Beat {
        beat: f64,
        bar: u32,
        beat_in_bar: u8,
        dsp_sample: u64,
    },
    Bar {
        bar: u32,
        dsp_sample: u64,
    },
    /// A grid line of a subdivision subscribed on the `BeatClock`; `index`
    /// counts the lines of the bar from its bar line, which is line 0.
    Subdivision {
        division: u8,
        index: u32,
        bar: u32,
        beat: f64,
        dsp_sample: u64,
    },
    ProgrammerRequest {
        event: AudioEventId,
        dsp_sample: u64,
    },
    EventStopped {
        event: AudioEventId,
    },
    /// The device list in `AudioDevices` changed; read it again.
    DeviceListChanged,
    /// The device behind `AudioInput` stopped delivering and the capture
    /// closed; `AudioInput::error` has the host's message.
    InputDeviceLost,
    /// `AudioInput::permission` changed, to this.
    InputPermission(AudioInputPermission),
    /// An output device request completed; `AudioState::output_format`
    /// describes the output in use.
    OutputDeviceChanged,
    /// An output device request failed; `AudioState::output_error` has the
    /// message. The output is back on the previous device when that
    /// reopened, otherwise there is none.
    OutputDeviceFailed,
}

impl acacia_ecs::Event for AudioNotice {}

const MAX_PENDING_NOTICES: usize = 4096;

#[derive(Default)]
pub(super) struct Notices {
    rust: VecDeque<AudioNotice>,
    managed: VecDeque<AudioNotice>,
    dropped: u64,
}

impl Notices {
    pub(super) fn record_dropped(&mut self, count: u64) {
        self.dropped = self.dropped.saturating_add(count);
    }
    pub fn push(&mut self, notice: AudioNotice) {
        if self.rust.len() == MAX_PENDING_NOTICES {
            self.rust.pop_front();
            self.dropped += 1;
        }
        if self.managed.len() == MAX_PENDING_NOTICES {
            self.managed.pop_front();
            self.dropped += 1;
        }
        self.rust.push_back(notice.clone());
        self.managed.push_back(notice);
    }
    pub fn drain_rust(&mut self) -> impl Iterator<Item = AudioNotice> + '_ {
        self.rust.drain(..)
    }
    pub fn poll_managed(&mut self) -> Option<AudioNotice> {
        self.managed.pop_front()
    }
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}
