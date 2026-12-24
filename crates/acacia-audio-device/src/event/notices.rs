use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioInputPermission;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_io::{AudioDeviceInfo, AudioDeviceKind, AudioDevices, AudioInput};
use acacia_ecs::{EventWriter, ResMut};
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum AudioNotice {
    ConcurrencyDecision(crate::AudioConcurrencyDecision),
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
        quantization: acacia_audio_clock::Quantization,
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
    DeviceListChanged(acacia_audio_io::AudioDeviceListChange),
    /// The device behind `AudioInput` stopped delivering and the capture
    /// closed; `AudioInputSession::error` has the host's message.
    InputDeviceLost {
        session: acacia_audio_io::AudioInputSessionId,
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
    SessionStateChanged(acacia_audio_io::AudioSessionChange),
}

impl acacia_ecs::Event for AudioNotice {}

pub struct StoredNotice {
    pub notice: AudioNotice,
    pub _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

/// Bounded zero-allocation DSP-to-game-thread bridge for audio notices.
///
/// The game thread drains this single queue into ECS `EventWriter<AudioNotice>`
/// and the unified `EngineEventQueue`.
pub struct Notices {
    entries: VecDeque<StoredNotice>,
    memory: acacia_audio_core::AudioMemory,
    dropped: u64,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Notices {
    pub fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Self, acacia_audio_core::AudioError> {
        let bytes = MAX_PENDING_NOTICES * size_of::<StoredNotice>();
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Self {
            entries: VecDeque::with_capacity(MAX_PENDING_NOTICES),
            dropped: 0,
            memory: memory.clone(),
            _storage: storage,
        })
    }

    pub fn pending_marker_events(&self) -> impl Iterator<Item = AudioEventId> + '_ {
        self.entries.iter().filter_map(|stored| match &stored.notice {
            AudioNotice::Marker { event, .. } => Some(*event),
            _ => None,
        })
    }

    pub fn record_dropped(&mut self, count: u64) {
        self.dropped = self.dropped.saturating_add(count);
    }

    /// Queue a notice for unified game-thread delivery.
    pub fn push(&mut self, notice: AudioNotice) {
        self.push_entry(notice, None);
    }

    pub(super) fn push_concurrency(&mut self, decision: crate::AudioConcurrencyDecision, name: &str) {
        debug_assert!(decision.name.is_empty());
        self.push_entry(AudioNotice::ConcurrencyDecision(decision), Some(name));
    }

    fn push_entry(&mut self, mut notice: AudioNotice, name: Option<&str>) {
        let bytes = match &notice {
            AudioNotice::ConcurrencyDecision(decision) => name.map_or(decision.name.capacity(), str::len),
            _ => 0,
        };
        let storage = if bytes > 0 {
            let Ok(storage) = self
                .memory
                .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)
            else {
                self.record_dropped(1);
                return;
            };
            Some(storage)
        } else {
            None
        };
        if let (AudioNotice::ConcurrencyDecision(decision), Some(name)) = (&mut notice, name) {
            decision.name = name.to_owned();
        }
        if self.entries.len() == MAX_PENDING_NOTICES {
            self.entries.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.entries.push_back(StoredNotice {
            notice,
            _storage: storage,
        });
    }

    pub fn drain(&mut self) -> impl Iterator<Item = AudioNotice> + '_ {
        self.entries.drain(..).map(|stored| stored.notice)
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

fn device_kind_code(kind: AudioDeviceKind) -> u8 {
    match kind {
        AudioDeviceKind::Input => 0,
        AudioDeviceKind::Output => 1,
    }
}

fn encode_device_entry(writer: &mut acacia_events::ArenaWriter<'_>, entry: &AudioDeviceInfo) -> bool {
    writer.write_u8(device_kind_code(entry.kind))
        && writer.write_u8(u8::from(entry.is_default))
        && writer.write_u8(entry.backend as u8)
        && writer.write_u16(entry.channels.unwrap_or(0))
        && writer.write_u32(entry.sample_rate.unwrap_or(0))
        && writer.write_str(&entry.id)
        && writer.write_str(&entry.name)
}

/// Publish one [`AudioNotice`] into the unified [`EngineEventQueue`].
///
/// For event-scoped notices (`Marker`, `ProgrammerRequest`, `EventStopped`),
/// callers pass resolved `marker_info` (`(name, position_seconds)`) and
/// `event_released` from `AudioEvents`; unknown markers and released
/// programmer requests are omitted, matching C# audio contract guarantees.
pub fn publish_notice_to_engine_queue(
    queue: &mut EngineEventQueue,
    notice: &AudioNotice,
    sample_rate: u32,
    marker_info: Option<(&str, f32)>,
    event_released: bool,
) -> bool {
    match notice {
        AudioNotice::Marker {
            event,
            marker,
            dsp_sample,
        } => {
            let Some((name, position_seconds)) = marker_info else {
                return false;
            };
            let draft = EventDraft {
                u32_0: event.0,
                u32_1: *marker,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                f32_0: position_seconds,
                ..EventDraft::new(EventId::AUDIO_MARKER, EventPhase::End)
            };
            queue.push_with_arena(draft, |w| w.write_str(name)).is_some()
        }
        AudioNotice::Beat {
            beat,
            bar,
            beat_in_bar,
            dsp_sample,
        } => queue
            .push(EventDraft {
                u32_0: u32::from(*beat_in_bar),
                u32_1: *bar,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                f64_0: *beat,
                ..EventDraft::new(EventId::AUDIO_BEAT, EventPhase::End)
            })
            .is_some(),
        AudioNotice::Bar { bar, dsp_sample } => queue
            .push(EventDraft {
                u32_1: *bar,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                ..EventDraft::new(EventId::AUDIO_BAR, EventPhase::End)
            })
            .is_some(),
        AudioNotice::Subdivision {
            quantization,
            index,
            bar,
            beat,
            dsp_sample,
        } => {
            let (kind, multiple) = quantization.wire_code();
            queue
                .push(EventDraft {
                    u32_0: u32::from(kind) | (u32::from(multiple) << 8),
                    u32_1: *bar,
                    u32_2: sample_rate,
                    u32_3: *index,
                    u64_aux: *dsp_sample,
                    f64_0: *beat,
                    ..EventDraft::new(EventId::AUDIO_SUBDIVISION, EventPhase::End)
                })
                .is_some()
        }
        AudioNotice::ProgrammerRequest { event, dsp_sample } => {
            if event_released {
                return false;
            }
            queue
                .push(EventDraft {
                    u32_0: event.0,
                    u32_2: sample_rate,
                    u64_aux: *dsp_sample,
                    ..EventDraft::new(EventId::AUDIO_PROGRAMMER_REQUEST, EventPhase::End)
                })
                .is_some()
        }
        AudioNotice::EventStopped { event } => queue
            .push(EventDraft {
                u32_0: event.0,
                u32_1: u32::from(event_released),
                ..EventDraft::new(EventId::AUDIO_EVENT_STOPPED, EventPhase::End)
            })
            .is_some(),
        AudioNotice::DeviceListChanged(change) => {
            let draft = EventDraft {
                u64_aux: change.previous_generation,
                subject_u64: change.generation,
                u32_0: change.previous.len() as u32,
                u32_1: change.current.len() as u32,
                ..EventDraft::new(EventId::AUDIO_DEVICE_LIST_CHANGED, EventPhase::End)
            };
            queue
                .push_with_arena(draft, |w| {
                    for entry in change.previous.iter().chain(change.current.iter()) {
                        if !encode_device_entry(w, entry) {
                            return false;
                        }
                    }
                    true
                })
                .is_some()
        }
        AudioNotice::InputDeviceLost { session } => queue
            .push(EventDraft {
                source_id: session.0,
                ..EventDraft::new(EventId::AUDIO_INPUT_DEVICE_LOST, EventPhase::End)
            })
            .is_some(),
        AudioNotice::InputPermission(state) => queue
            .push(EventDraft {
                u32_0: u32::from(state.code()),
                ..EventDraft::new(EventId::AUDIO_INPUT_PERMISSION, EventPhase::End)
            })
            .is_some(),
        AudioNotice::OutputDeviceChanged => queue
            .push(EventDraft {
                u32_0: 1,
                ..EventDraft::new(EventId::AUDIO_OUTPUT_DEVICE_CHANGED, EventPhase::End)
            })
            .is_some(),
        AudioNotice::OutputDeviceFailed => queue
            .push(EventDraft {
                u32_0: 0,
                ..EventDraft::new(EventId::AUDIO_OUTPUT_DEVICE_FAILED, EventPhase::End)
            })
            .is_some(),
        AudioNotice::SessionStateChanged(change) => queue
            .push(EventDraft {
                u32_0: change.state as u32,
                u32_1: change.reason as u32,
                u32_2: change.recovery as u32,
                ..EventDraft::new(EventId::AUDIO_SESSION_STATE_CHANGED, EventPhase::End)
            })
            .is_some(),
        AudioNotice::ConcurrencyDecision(decision) => {
            let (playback_kind, playback_id) = match decision.playback {
                crate::AudioConcurrencyPlayback::Event(id) => (0u8, id.0),
                crate::AudioConcurrencyPlayback::Voice(id) => (1u8, id.0),
            };
            let (replacement_kind, replacement_id) = match decision.replacement {
                Some(crate::AudioConcurrencyPlayback::Event(id)) => (0u8, id.0),
                Some(crate::AudioConcurrencyPlayback::Voice(id)) => (1u8, id.0),
                None => (255u8, 0),
            };
            let draft = EventDraft {
                source_id: decision.owner,
                u64_aux: decision.dsp_sample,
                u32_0: decision.sample_rate,
                u32_1: playback_id,
                u32_2: replacement_id,
                ..EventDraft::new(EventId::AUDIO_CONCURRENCY_DECISION, EventPhase::End)
            };
            queue
                .push_with_arena(draft, |w| {
                    w.write_u8(decision.kind as u8)
                        && w.write_u8(playback_kind)
                        && w.write_u8(replacement_kind)
                        && w.write_u8(decision.scope as u8)
                        && w.write_u8(decision.reason as u8)
                        && w.write_u8(decision.rule.map_or(255, |rule| rule as u8))
                        && w.write_str(&decision.name)
                })
                .is_some()
        }
    }
}

pub fn audio_device_watch(devices: Option<ResMut<'_, AudioDevices>>, mut notices: EventWriter<'_, AudioNotice>) {
    if let Some(mut devices) = devices
        && let Some(change) = devices.take_change()
    {
        notices.send(AudioNotice::DeviceListChanged(change));
    }
}

pub fn audio_input_watch(input: Option<ResMut<'_, AudioInput>>, mut notices: EventWriter<'_, AudioNotice>) {
    if let Some(mut input) = input
        && let Some(state) = input.watch(|session| notices.send(AudioNotice::InputDeviceLost { session }))
    {
        notices.send(AudioNotice::InputPermission(state));
    }
}

#[cfg(test)]
#[path = "../tests/event/notices.rs"]
pub(crate) mod tests;
