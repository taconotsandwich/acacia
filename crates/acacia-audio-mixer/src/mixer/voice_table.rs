use crate::mixer::state::ActiveVoice;

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{
    AudioError, AudioMemory, AudioMemoryCategory, VoiceId, memory::MemoryReservation,
};
test_access! {

pub(crate) const MAX_PHYSICAL_VOICES: usize = 256;
}

pub const MAX_VIRTUAL_VOICES: usize = 4096;
test_access! {

#[derive(Debug)]
pub(crate) enum TableInsert<T> {
    Inserted,
    Replaced(T),
    Evicted(T),
    Rejected(T),
}
}

pub struct VoiceTable {
    slots: Box<[Option<ActiveVoice>]>,
    len: usize,
    memory: AudioMemory,
    _reservation: MemoryReservation,
}

impl VoiceTable {
    pub(crate) fn reserve_restore(&self) -> Result<MemoryReservation, AudioError> {
        reserve_slots::<ActiveVoice>(&self.memory, self.slots.len())
    }

    pub(crate) fn restore_slots(
        &mut self,
        slots: Vec<Option<ActiveVoice>>,
        reservation: MemoryReservation,
    ) {
        assert_eq!(
            slots.len(),
            self.slots.len(),
            "validated checkpoint slot count"
        );
        assert_eq!(
            slots.capacity(),
            slots.len(),
            "checkpoint uses admitted capacity"
        );
        self.len = slots.iter().flatten().count();
        self.slots = slots.into_boxed_slice();
        self._reservation = reservation;
    }

    pub(crate) fn new(virtual_voices: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let capacity = virtual_voices.clamp(1, MAX_VIRTUAL_VOICES);
        let reservation = reserve_slots::<ActiveVoice>(memory, capacity)?;
        Ok(Self {
            slots: empty_slots(capacity),
            len: 0,
            memory: memory.clone(),
            _reservation: reservation,
        })
    }
    test_access! {

        pub(crate) fn insert(&mut self, voice: ActiveVoice) -> TableInsert<ActiveVoice> {
            if let Some(slot) = self
                .slots
                .iter_mut()
                .find(|slot| slot.as_ref().is_some_and(|active| active.id == voice.id))
            {
                let replaced = slot.replace(voice).expect("matched slot contains a voice");
                return TableInsert::Replaced(replaced);
            }

            if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(voice);
                self.len += 1;
                return TableInsert::Inserted;
            }

            let Some((index, lowest)) = self
                .slots
                .iter()
                .enumerate()
                .filter_map(|(index, slot)| slot.as_ref().map(|voice| (index, voice)))
                .filter(|(_, voice)| !voice.protected)
                .min_by_key(|(_, voice)| voice.priority)
            else {
                return TableInsert::Rejected(voice);
            };
            if voice.priority <= lowest.priority {
                return TableInsert::Rejected(voice);
            }

            let evicted = self.slots[index]
                .replace(voice)
                .expect("full table slot contains a voice");
            TableInsert::Evicted(evicted)
        }
    }

    pub fn get(&self, id: &VoiceId) -> Option<&ActiveVoice> {
        self.slots
            .iter()
            .filter_map(Option::as_ref)
            .find(|voice| voice.id == *id)
    }
    test_access! {

        pub(crate) fn get_mut(&mut self, id: &VoiceId) -> Option<&mut ActiveVoice> {
            self.slots
                .iter_mut()
                .filter_map(Option::as_mut)
                .find(|voice| voice.id == *id)
        }
    }

    pub(crate) fn take(&mut self, id: &VoiceId) -> Option<ActiveVoice> {
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|voice| voice.id == *id))?;
        self.len -= 1;
        slot.take()
    }
    test_access! {

        pub(crate) fn slots(&self) -> &[Option<ActiveVoice>] {
            &self.slots
        }
    }

    pub(crate) fn free_slots(&self) -> usize {
        self.slots.len() - self.len
    }

    pub(crate) fn slots_mut(&mut self) -> &mut [Option<ActiveVoice>] {
        &mut self.slots
    }

    pub(crate) fn record_removed_slots(&mut self, count: usize) {
        self.len -= count;
    }

    pub(crate) fn drain(&mut self, mut take: impl FnMut(ActiveVoice)) {
        for slot in &mut self.slots {
            if let Some(voice) = slot.take() {
                take(voice);
            }
        }
        self.len = 0;
    }

    #[cfg(any(
        all(
            test,
            any(
                feature = "dimension-3d",
                all(feature = "wav", not(target_arch = "wasm32"))
            )
        ),
        feature = "test-support"
    ))]
    pub fn iter(&self) -> impl Iterator<Item = &ActiveVoice> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn len(&self) -> usize {
        self.len
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn contains_key(&self, id: &VoiceId) -> bool {
        self.get(id).is_some()
    }
}

#[derive(Debug)]
pub struct ScheduledVoice {
    pub voice: ActiveVoice,
}

impl ScheduledVoice {
    pub fn dsp_sample(&self) -> u64 {
        self.voice
            .start_at
            .as_ref()
            .map_or(0, acacia_audio_clock::ScheduledTime::dsp_sample)
    }

    fn priority(&self) -> u8 {
        self.voice.priority
    }
}

pub struct ScheduledTable {
    slots: Box<[Option<ScheduledVoice>]>,
    len: usize,
    memory: AudioMemory,
    _reservation: MemoryReservation,
}

impl ScheduledTable {
    pub(crate) fn reserve_restore(&self) -> Result<MemoryReservation, AudioError> {
        reserve_slots::<ScheduledVoice>(&self.memory, self.slots.len())
    }

    pub(crate) fn restore_slots(
        &mut self,
        slots: Vec<Option<ScheduledVoice>>,
        reservation: MemoryReservation,
    ) {
        assert_eq!(
            slots.len(),
            self.slots.len(),
            "validated checkpoint slot count"
        );
        assert_eq!(
            slots.capacity(),
            slots.len(),
            "checkpoint uses admitted capacity"
        );
        self.len = slots.iter().flatten().count();
        self.slots = slots.into_boxed_slice();
        self._reservation = reservation;
    }

    pub(crate) fn new(virtual_voices: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let capacity = virtual_voices.clamp(1, MAX_VIRTUAL_VOICES);
        let reservation = reserve_slots::<ScheduledVoice>(memory, capacity)?;
        Ok(Self {
            slots: empty_slots(capacity),
            len: 0,
            memory: memory.clone(),
            _reservation: reservation,
        })
    }
    test_access! {

        pub(crate) fn insert(&mut self, scheduled: ScheduledVoice) -> TableInsert<ScheduledVoice> {
            if let Some(slot) = self.slots.iter_mut().find(|slot| {
                slot.as_ref()
                    .is_some_and(|active| active.voice.id == scheduled.voice.id)
            }) {
                let replaced = slot
                    .replace(scheduled)
                    .expect("matched slot contains a scheduled voice");
                return TableInsert::Replaced(replaced);
            }

            if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(scheduled);
                self.len += 1;
                return TableInsert::Inserted;
            }

            let Some((index, lowest)) = self
                .slots
                .iter()
                .enumerate()
                .filter_map(|(index, slot)| slot.as_ref().map(|voice| (index, voice)))
                .filter(|(_, scheduled)| !scheduled.voice.protected)
                .min_by_key(|(_, voice)| voice.priority())
            else {
                return TableInsert::Rejected(scheduled);
            };
            if scheduled.priority() <= lowest.priority() {
                return TableInsert::Rejected(scheduled);
            }

            let evicted = self.slots[index]
                .replace(scheduled)
                .expect("full table slot contains a scheduled voice");
            TableInsert::Evicted(evicted)
        }
    }

    pub(crate) fn take(&mut self, id: &VoiceId) -> Option<ScheduledVoice> {
        let slot = self.slots.iter_mut().find(|slot| {
            slot.as_ref()
                .is_some_and(|scheduled| scheduled.voice.id == *id)
        })?;
        self.len -= 1;
        slot.take()
    }
    test_access! {

        pub(crate) fn get_mut(&mut self, id: &VoiceId) -> Option<&mut ScheduledVoice> {
            self.slots
                .iter_mut()
                .filter_map(Option::as_mut)
                .find(|scheduled| scheduled.voice.id == *id)
        }
    }

    pub(crate) fn take_next_ready(&mut self, current_sample: u64) -> Option<ScheduledVoice> {
        let index = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let scheduled = slot.as_ref()?;
                (scheduled.dsp_sample() <= current_sample)
                    .then_some((index, scheduled.dsp_sample()))
            })
            .min_by_key(|(index, dsp_sample)| (*dsp_sample, *index))?
            .0;
        self.len -= 1;
        self.slots[index].take()
    }

    pub(crate) fn next_dsp_sample(&self, now: u64) -> Option<u64> {
        self.slots
            .iter()
            .filter_map(|slot| slot.as_ref().map(|scheduled| scheduled.dsp_sample()))
            .filter(|sample| *sample > now)
            .min()
    }

    pub(crate) fn take_next_stopped(&mut self, sample: u64) -> Option<ScheduledVoice> {
        let index = self.slots.iter().position(|slot| {
            slot.as_ref()
                .and_then(|entry| entry.voice.pending_stop.as_ref())
                .is_some_and(|stop| !stop.started && stop.at.dsp_sample() <= sample)
        })?;
        self.len -= 1;
        self.slots[index].take()
    }
    test_access! {

        pub(crate) fn slots(&self) -> &[Option<ScheduledVoice>] {
            &self.slots
        }
    }

    pub(crate) fn slots_mut(&mut self) -> &mut [Option<ScheduledVoice>] {
        &mut self.slots
    }

    pub(crate) fn drain(&mut self, mut take: impl FnMut(ScheduledVoice)) {
        for slot in &mut self.slots {
            if let Some(voice) = slot.take() {
                take(voice);
            }
        }
        self.len = 0;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn iter(&self) -> impl Iterator<Item = &ScheduledVoice> {
        self.slots.iter().filter_map(Option::as_ref)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn len(&self) -> usize {
        self.len
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}
test_access! {

fn empty_slots<T>(capacity: usize) -> Box<[Option<T>]> {
    let mut slots = Vec::with_capacity(capacity);
    slots.resize_with(capacity, || None);
    slots.into_boxed_slice()
}
}

fn reserve_slots<T>(
    memory: &AudioMemory,
    capacity: usize,
) -> Result<MemoryReservation, AudioError> {
    let bytes = capacity
        .checked_mul(size_of::<Option<T>>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or(AudioError::InvalidParameter {
            name: "voice table",
            reason: "storage exceeds the addressable range",
        })?;
    memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)
}

impl std::fmt::Debug for VoiceTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceTable")
            .field("slots", &self.slots)
            .field("len", &self.len)
            .field("storage", &self._reservation)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ScheduledTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScheduledTable")
            .field("slots", &self.slots)
            .field("len", &self.len)
            .field("storage", &self._reservation)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "../tests/mixer/voice_table_memory.rs"]
mod memory_tests;
