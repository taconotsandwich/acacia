//! The audio engine's notices: one event type per kind, which Rust reads with
//! an `EventReader` of that type and C# reads from the unified
//! [`EngineEventQueue`]. Each kind names the source it belongs to, so a reader
//! filters the way C# subscribes on that source.

use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioInputPermission;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_io::{
    AudioDeviceInfo, AudioDeviceKind, AudioDeviceListChange, AudioDevices, AudioInput, AudioInputSessionId,
    AudioSessionChange,
};
use acacia_ecs::{EventWriter, ResMut};
use acacia_events::{EngineEventQueue, EventDraft, EventId, EventPhase};
use std::collections::VecDeque;

/// A marker on an event instance's timeline was crossed. `index` is the
/// marker's place in the event's marker list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioMarkerNotice {
    pub event: AudioEventId,
    pub index: u32,
    pub dsp_sample: u64,
}

/// A beat of the `BeatClock`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AudioBeatEvent {
    pub beat: f64,
    pub bar: u32,
    pub beat_in_bar: u8,
    pub dsp_sample: u64,
}

impl AudioBeatEvent {
    pub const fn new(beat: f64, bar: u32, beat_in_bar: u8, dsp_sample: u64) -> Self {
        Self {
            beat,
            bar,
            beat_in_bar,
            dsp_sample,
        }
    }
}

/// The first beat of a bar of the `BeatClock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioBarEvent {
    pub bar: u32,
    pub dsp_sample: u64,
}

impl AudioBarEvent {
    pub const fn new(bar: u32, dsp_sample: u64) -> Self {
        Self { bar, dsp_sample }
    }
}

/// A grid line of a subdivision subscribed on the `BeatClock`; `index`
/// counts the origin-anchored grid lines within the bar, starting at zero.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AudioSubdivisionEvent {
    pub quantization: Quantization,
    pub index: u32,
    pub bar: u32,
    pub beat: f64,
    pub dsp_sample: u64,
}

impl AudioSubdivisionEvent {
    pub const fn new(quantization: Quantization, index: u32, bar: u32, beat: f64, dsp_sample: u64) -> Self {
        Self {
            quantization,
            index,
            bar,
            beat,
            dsp_sample,
        }
    }
}

/// An event instance reached a programmer instrument that has no clip yet;
/// `AudioEvents::set_programmer_clip` answers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioProgrammerRequest {
    pub event: AudioEventId,
    pub dsp_sample: u64,
}

/// An event instance stopped and plays no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioEventStoppedNotice {
    pub event: AudioEventId,
}

/// The device behind an input session stopped delivering and the capture
/// closed; `AudioInputSession::error` has the host's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioInputDeviceLost {
    pub session: AudioInputSessionId,
}

impl AudioInputDeviceLost {
    pub const fn new(session: AudioInputSessionId) -> Self {
        Self { session }
    }
}

/// `AudioInput::permission` changed, to `permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioInputPermissionChanged {
    pub permission: AudioInputPermission,
}

impl AudioInputPermissionChanged {
    pub const fn new(permission: AudioInputPermission) -> Self {
        Self { permission }
    }
}

/// An output device request completed; `AudioState::output_format`
/// describes the output in use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioOutputDeviceChanged;

/// An output device request failed; `AudioState::output_error` has the
/// message. The output is back on the previous device when that reopened,
/// otherwise there is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioOutputDeviceFailed;

impl acacia_ecs::Event for crate::AudioConcurrencyDecision {}
impl acacia_ecs::Event for AudioMarkerNotice {}
impl acacia_ecs::Event for AudioBeatEvent {}
impl acacia_ecs::Event for AudioBarEvent {}
impl acacia_ecs::Event for AudioSubdivisionEvent {}
impl acacia_ecs::Event for AudioProgrammerRequest {}
impl acacia_ecs::Event for AudioEventStoppedNotice {}
impl acacia_ecs::Event for AudioInputDeviceLost {}
impl acacia_ecs::Event for AudioInputPermissionChanged {}
impl acacia_ecs::Event for AudioOutputDeviceChanged {}
impl acacia_ecs::Event for AudioOutputDeviceFailed {}

/// Registers the event type of every audio notice kind in `world`.
pub fn register_notice_events(world: &mut acacia_ecs::World) {
    world.register_event::<crate::AudioConcurrencyDecision>();
    world.register_event::<AudioMarkerNotice>();
    world.register_event::<AudioBeatEvent>();
    world.register_event::<AudioBarEvent>();
    world.register_event::<AudioSubdivisionEvent>();
    world.register_event::<AudioProgrammerRequest>();
    world.register_event::<AudioEventStoppedNotice>();
    world.register_event::<AudioDeviceListChange>();
    world.register_event::<AudioInputDeviceLost>();
    world.register_event::<AudioInputPermissionChanged>();
    world.register_event::<AudioOutputDeviceChanged>();
    world.register_event::<AudioOutputDeviceFailed>();
    world.register_event::<AudioSessionChange>();
}

/// One notice the audio engine raised for the game thread, kept in the order
/// it was raised. The game thread sends each as the event of its own type.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingNotice {
    ConcurrencyDecision(crate::AudioConcurrencyDecision),
    Marker(AudioMarkerNotice),
    Beat(AudioBeatEvent),
    Bar(AudioBarEvent),
    Subdivision(AudioSubdivisionEvent),
    ProgrammerRequest(AudioProgrammerRequest),
    EventStopped(AudioEventStoppedNotice),
}

pub struct StoredNotice {
    pub notice: PendingNotice,
    pub _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

/// Bounded zero-allocation DSP-to-game-thread bridge for audio notices.
///
/// The game thread drains this single queue into the ECS event of each
/// notice's type and the unified `EngineEventQueue`.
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
            PendingNotice::Marker(marker) => Some(marker.event),
            _ => None,
        })
    }

    pub fn record_dropped(&mut self, count: u64) {
        self.dropped = self.dropped.saturating_add(count);
    }

    /// Queue a notice for unified game-thread delivery.
    pub fn push(&mut self, notice: PendingNotice) {
        self.push_entry(notice, None);
    }

    pub(super) fn push_concurrency(&mut self, decision: crate::AudioConcurrencyDecision, name: &str) {
        debug_assert!(decision.name.is_empty());
        self.push_entry(PendingNotice::ConcurrencyDecision(decision), Some(name));
    }

    fn push_entry(&mut self, mut notice: PendingNotice, name: Option<&str>) {
        let bytes = match &notice {
            PendingNotice::ConcurrencyDecision(decision) => name.map_or(decision.name.capacity(), str::len),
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
        if let (PendingNotice::ConcurrencyDecision(decision), Some(name)) = (&mut notice, name) {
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

    pub fn drain(&mut self) -> impl Iterator<Item = PendingNotice> + '_ {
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

/// Publish one [`PendingNotice`] into the unified [`EngineEventQueue`].
///
/// For event-scoped notices (`Marker`, `ProgrammerRequest`, `EventStopped`),
/// callers pass resolved `marker_info` (`(name, position_seconds)`) and
/// `event_released` from `AudioEvents`; unknown markers and released
/// programmer requests are omitted, matching C# audio contract guarantees.
pub fn publish_notice_to_engine_queue(
    queue: &mut EngineEventQueue,
    notice: &PendingNotice,
    sample_rate: u32,
    marker_info: Option<(&str, f32)>,
    event_released: bool,
) -> bool {
    match notice {
        PendingNotice::Marker(AudioMarkerNotice {
            event,
            index,
            dsp_sample,
        }) => {
            let Some((name, position_seconds)) = marker_info else {
                return false;
            };
            let draft = EventDraft {
                u32_0: event.raw(),
                u32_1: *index,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                f32_0: position_seconds,
                ..EventDraft::new(EventId::AUDIO_MARKER, EventPhase::End)
            };
            queue.push_with_arena(draft, |w| w.write_str(name)).is_some()
        }
        PendingNotice::Beat(AudioBeatEvent {
            beat,
            bar,
            beat_in_bar,
            dsp_sample,
        }) => queue
            .push(EventDraft {
                u32_0: u32::from(*beat_in_bar),
                u32_1: *bar,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                f64_0: *beat,
                ..EventDraft::new(EventId::AUDIO_BEAT, EventPhase::End)
            })
            .is_some(),
        PendingNotice::Bar(AudioBarEvent { bar, dsp_sample }) => queue
            .push(EventDraft {
                u32_1: *bar,
                u32_2: sample_rate,
                u64_aux: *dsp_sample,
                ..EventDraft::new(EventId::AUDIO_BAR, EventPhase::End)
            })
            .is_some(),
        PendingNotice::Subdivision(AudioSubdivisionEvent {
            quantization,
            index,
            bar,
            beat,
            dsp_sample,
        }) => {
            let (kind, multiple) = acacia_audio_clock::engine::wire_code(*quantization);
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
        PendingNotice::ProgrammerRequest(AudioProgrammerRequest { event, dsp_sample }) => {
            if event_released {
                return false;
            }
            queue
                .push(EventDraft {
                    u32_0: event.raw(),
                    u32_2: sample_rate,
                    u64_aux: *dsp_sample,
                    ..EventDraft::new(EventId::AUDIO_PROGRAMMER_REQUEST, EventPhase::End)
                })
                .is_some()
        }
        PendingNotice::EventStopped(AudioEventStoppedNotice { event }) => queue
            .push(EventDraft {
                u32_0: event.raw(),
                u32_1: u32::from(event_released),
                ..EventDraft::new(EventId::AUDIO_EVENT_STOPPED, EventPhase::End)
            })
            .is_some(),
        PendingNotice::ConcurrencyDecision(decision) => decision.publish(queue),
    }
}

/// A notice that C# reads from the unified [`EngineEventQueue`] with nothing
/// the audio engine looks up first: a concurrency decision, which carries its
/// own sample rate, or a device, input, output or session notice.
pub trait EngineQueueNotice {
    /// Writes the notice into `queue`; false when the queue had no room.
    fn publish(&self, queue: &mut EngineEventQueue) -> bool;
}

impl EngineQueueNotice for crate::AudioConcurrencyDecision {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        let (playback_kind, playback_id) = match self.playback {
            crate::AudioConcurrencyPlayback::Event(id) => (0u8, id.raw()),
            crate::AudioConcurrencyPlayback::Voice(id) => (1u8, id.raw()),
        };
        let (replacement_kind, replacement_id) = match self.replacement {
            Some(crate::AudioConcurrencyPlayback::Event(id)) => (0u8, id.raw()),
            Some(crate::AudioConcurrencyPlayback::Voice(id)) => (1u8, id.raw()),
            None => (255u8, 0),
        };
        let draft = EventDraft {
            source_id: acacia_audio_core::engine::owner_code(self.owner),
            u64_aux: self.dsp_sample,
            u32_0: self.sample_rate,
            u32_1: playback_id,
            u32_2: replacement_id,
            ..EventDraft::new(EventId::AUDIO_CONCURRENCY_DECISION, EventPhase::End)
        };
        queue
            .push_with_arena(draft, |w| {
                w.write_u8(self.kind as u8)
                    && w.write_u8(playback_kind)
                    && w.write_u8(replacement_kind)
                    && w.write_u8(self.scope as u8)
                    && w.write_u8(self.reason as u8)
                    && w.write_u8(self.rule.map_or(255, |rule| rule as u8))
                    && w.write_str(&self.name)
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioDeviceListChange {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        let draft = EventDraft {
            u64_aux: self.previous_generation,
            subject_u64: self.generation,
            u32_0: self.previous.len() as u32,
            u32_1: self.current.len() as u32,
            ..EventDraft::new(EventId::AUDIO_DEVICE_LIST_CHANGED, EventPhase::End)
        };
        queue
            .push_with_arena(draft, |w| {
                for entry in self.previous.iter().chain(self.current.iter()) {
                    if !encode_device_entry(w, entry) {
                        return false;
                    }
                }
                true
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioInputDeviceLost {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        queue
            .push(EventDraft {
                source_id: self.session.raw(),
                ..EventDraft::new(EventId::AUDIO_INPUT_DEVICE_LOST, EventPhase::End)
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioInputPermissionChanged {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        queue
            .push(EventDraft {
                u32_0: u32::from(acacia_audio_core::engine::permission_code(self.permission)),
                ..EventDraft::new(EventId::AUDIO_INPUT_PERMISSION, EventPhase::End)
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioOutputDeviceChanged {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        queue
            .push(EventDraft {
                u32_0: 1,
                ..EventDraft::new(EventId::AUDIO_OUTPUT_DEVICE_CHANGED, EventPhase::End)
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioOutputDeviceFailed {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        queue
            .push(EventDraft {
                u32_0: 0,
                ..EventDraft::new(EventId::AUDIO_OUTPUT_DEVICE_FAILED, EventPhase::End)
            })
            .is_some()
    }
}

impl EngineQueueNotice for AudioSessionChange {
    fn publish(&self, queue: &mut EngineEventQueue) -> bool {
        queue
            .push(EventDraft {
                u32_0: self.state as u32,
                u32_1: self.reason as u32,
                u32_2: self.recovery as u32,
                ..EventDraft::new(EventId::AUDIO_SESSION_STATE_CHANGED, EventPhase::End)
            })
            .is_some()
    }
}

pub fn audio_device_watch(
    devices: Option<ResMut<'_, AudioDevices>>,
    mut changes: EventWriter<'_, AudioDeviceListChange>,
) {
    if let Some(mut devices) = devices
        && let Some(change) = acacia_audio_io::engine::take_device_change(&mut devices)
    {
        changes.send(change);
    }
}

pub fn audio_input_watch(
    input: Option<ResMut<'_, AudioInput>>,
    mut lost: EventWriter<'_, AudioInputDeviceLost>,
    mut permissions: EventWriter<'_, AudioInputPermissionChanged>,
) {
    if let Some(mut input) = input
        && let Some(permission) =
            acacia_audio_io::engine::watch_input(&mut input, |session| lost.send(AudioInputDeviceLost { session }))
    {
        permissions.send(AudioInputPermissionChanged { permission });
    }
}

#[cfg(test)]
#[path = "../tests/event/notices.rs"]
pub(crate) mod tests;
