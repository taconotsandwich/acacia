use super::instance::AudioEventId;
use crate::AudioInputPermission;
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum AudioNotice {
    ConcurrencyDecision(crate::ConcurrencyDecision),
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
    /// counts the origin-anchored grid lines within the bar, starting at zero.
    Subdivision {
        quantization: crate::Quantization,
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
    /// A coherent change from the previously reported device list to the latest
    /// enumeration. The snapshots remain valid after later host changes.
    DeviceListChanged(crate::AudioDeviceListChange),
    /// The device behind `AudioInput` stopped delivering and the capture
    /// closed; `AudioInputSession::error` has the host's message.
    InputDeviceLost {
        session: crate::AudioInputSessionId,
    },
    /// `AudioInput::permission` changed, to this.
    InputPermission(AudioInputPermission),
    /// An output device request completed; `AudioState::output_format`
    /// describes the output in use.
    OutputDeviceChanged,
    /// An output device request failed; `AudioState::output_error` has the
    /// message. The output is back on the previous device when that
    /// reopened, otherwise there is none.
    OutputDeviceFailed,
    /// Operating-system audio ownership changed; session activation failures
    /// leave `ResumeRequired` and a message in `AudioState::session_error`.
    SessionStateChanged(crate::AudioSessionChange),
}

impl acacia_ecs::Event for AudioNotice {}

pub(crate) const MAX_PENDING_NOTICES: usize = 4096;

pub(crate) struct StoredNotice {
    pub notice: AudioNotice,
    pub _storage: Option<crate::memory::MemoryReservation>,
}

pub(crate) struct Notices {
    rust: VecDeque<StoredNotice>,
    managed: VecDeque<StoredNotice>,
    memory: crate::AudioMemory,
    dropped: u64,
    #[cfg(feature = "ffi")]
    polled_device_changes: Vec<crate::AudioDeviceListChange>,
    _storage: crate::memory::MemoryReservation,
}

#[cfg(feature = "ffi")]
impl crate::AudioEvents {
    /// Device payloads in the last nonempty-capacity ABI poll remain readable
    /// until the next poll. Retaining the snapshots isolates reads from hotplug.
    pub(crate) fn begin_device_change_poll(&mut self) {
        self.notices.polled_device_changes.clear();
    }

    pub(crate) fn retain_polled_device_change(
        &mut self,
        change: crate::AudioDeviceListChange,
    ) -> u32 {
        assert!(self.notices.polled_device_changes.len() < MAX_PENDING_NOTICES);
        let index = self.notices.polled_device_changes.len() as u32;
        self.notices.polled_device_changes.push(change);
        index
    }

    pub(crate) fn polled_device_change(&self, index: u32) -> Option<&crate::AudioDeviceListChange> {
        self.notices.polled_device_changes.get(index as usize)
    }
}

impl Notices {
    pub(super) fn new(memory: &crate::AudioMemory) -> Result<Self, crate::AudioError> {
        let bytes = 2 * MAX_PENDING_NOTICES * size_of::<StoredNotice>();
        #[cfg(feature = "ffi")]
        let bytes = bytes + MAX_PENDING_NOTICES * size_of::<crate::AudioDeviceListChange>();
        let storage = memory.reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Self {
            rust: VecDeque::with_capacity(MAX_PENDING_NOTICES),
            managed: VecDeque::with_capacity(MAX_PENDING_NOTICES),
            dropped: 0,
            memory: memory.clone(),
            #[cfg(feature = "ffi")]
            polled_device_changes: Vec::with_capacity(MAX_PENDING_NOTICES),
            _storage: storage,
        })
    }

    pub(super) fn pending_marker_events(&self) -> impl Iterator<Item = AudioEventId> + '_ {
        self.rust
            .iter()
            .chain(&self.managed)
            .filter_map(|stored| match &stored.notice {
                AudioNotice::Marker { event, .. } => Some(*event),
                _ => None,
            })
    }

    pub(super) fn record_dropped(&mut self, count: u64) {
        self.dropped = self.dropped.saturating_add(count);
    }
    /// Queue a notice for Rust readers and managed scripts alike.
    pub fn push(&mut self, notice: AudioNotice) {
        self.push_pair(notice, None);
    }

    pub(super) fn push_concurrency(&mut self, decision: crate::ConcurrencyDecision, name: &str) {
        debug_assert!(decision.name.is_empty());
        self.push_pair(AudioNotice::ConcurrencyDecision(decision), Some(name));
    }

    fn push_pair(&mut self, mut notice: AudioNotice, name: Option<&str>) {
        let (first, second) = match &notice {
            AudioNotice::ConcurrencyDecision(decision) => name
                .map_or((decision.name.len(), decision.name.capacity()), |name| {
                    (name.len(), name.len())
                }),
            _ => (0, 0),
        };
        let storage = if first + second > 0 {
            let Ok(mut storage) = self
                .memory
                .reserve(crate::AudioMemoryCategory::Dsp, (first + second) as u64)
            else {
                self.record_dropped(2);
                return;
            };
            (Some(storage.split(first as u64)), Some(storage))
        } else {
            (None, None)
        };
        if let (AudioNotice::ConcurrencyDecision(decision), Some(name)) = (&mut notice, name) {
            decision.name = name.to_owned();
        }
        Self::enqueue(
            &mut self.rust,
            &mut self.dropped,
            StoredNotice {
                notice: notice.clone(),
                _storage: storage.0,
            },
        );
        Self::enqueue(
            &mut self.managed,
            &mut self.dropped,
            StoredNotice {
                notice,
                _storage: storage.1,
            },
        );
    }

    /// Queue a notice for managed scripts only: the kinds Rust readers get
    /// from the ECS event stream instead.
    pub fn push_managed(&mut self, notice: AudioNotice) {
        let bytes = match &notice {
            AudioNotice::ConcurrencyDecision(decision) => decision.name.capacity(),
            _ => 0,
        };
        let storage = if bytes > 0 {
            let Ok(storage) = self
                .memory
                .reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)
            else {
                self.record_dropped(1);
                return;
            };
            Some(storage)
        } else {
            None
        };
        Self::enqueue(
            &mut self.managed,
            &mut self.dropped,
            StoredNotice {
                notice,
                _storage: storage,
            },
        );
    }
    fn enqueue(queue: &mut VecDeque<StoredNotice>, dropped: &mut u64, notice: StoredNotice) {
        if queue.len() == MAX_PENDING_NOTICES {
            queue.pop_front();
            *dropped = dropped.saturating_add(1);
        }
        queue.push_back(notice);
    }
    pub fn drain_rust(&mut self) -> impl Iterator<Item = AudioNotice> + '_ {
        self.rust.drain(..).map(|stored| stored.notice)
    }
    pub(crate) fn poll_managed_entry(&mut self) -> Option<StoredNotice> {
        self.managed.pop_front()
    }
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

#[cfg(test)]
#[path = "../tests/event/notices.rs"]
mod tests;
