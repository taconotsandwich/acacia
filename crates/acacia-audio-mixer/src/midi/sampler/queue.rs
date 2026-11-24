use crate::{MidiMessage, MidiQueueOptions};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
pub(super) mod recording;

#[derive(Debug)]
pub struct Packet {
    #[cfg(feature = "test-support")]
    pub message: MidiMessage,
    #[cfg(not(feature = "test-support"))]
    pub(crate) message: MidiMessage,
    #[cfg(feature = "test-support")]
    pub at: ScheduledTime,
    #[cfg(not(feature = "test-support"))]
    pub(crate) at: ScheduledTime,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Packet {
    test_access! {
        pub(crate) fn new(
            message: MidiMessage,
            at: ScheduledTime,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            Self::prepare(message.as_bytes().len(), at, memory, || Ok(message))
        }
    }
}
test_access! {

struct Slot {
    packet: Option<Packet>,
    pending: bool,
    serial: u64,
}
}

test_access! {

/// Consumed packets stay in their slots until a command swaps them out for
/// deferred reclamation. Dispatching must never free a message or deadline.
pub(super) struct Queue {
    slots: acacia_audio_core::memory::buffer::DspBuffer<Slot>,
    max_bytes: u64,
    pending_bytes: u64,
    next_serial: u64,
    pub pending: u32,
    pub rejected: u64,
    pub late: u64,
}
}

impl Queue {
    pub fn new(
        options: MidiQueueOptions,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(Self {
            slots: acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                options.capacity as usize,
                memory,
                |_| {
                    Ok(Slot {
                        packet: None,
                        pending: false,
                        serial: 0,
                    })
                },
            )?,
            max_bytes: u64::from(options.max_bytes),
            pending_bytes: 0,
            next_serial: 0,
            pending: 0,
            rejected: 0,
            late: 0,
        })
    }

    pub fn push(&mut self, packet: Packet) -> Result<Option<Packet>, Packet> {
        let bytes = packet.message.as_bytes().len() as u64;
        let slot = self
            .slots
            .iter_mut()
            .filter(|slot| !slot.pending)
            .max_by_key(|slot| {
                slot.packet
                    .as_ref()
                    .map_or(0, |packet| packet.message.as_bytes().len())
            });
        let Some(slot) = slot else {
            self.rejected = self.rejected.saturating_add(1);
            return Err(packet);
        };
        if self.pending_bytes + bytes > self.max_bytes {
            self.rejected = self.rejected.saturating_add(1);
            return Err(packet);
        }
        self.pending_bytes += bytes;
        self.next_serial = self.next_serial.wrapping_add(1);
        slot.serial = self.next_serial;
        slot.pending = true;
        self.pending += 1;
        Ok(slot.packet.replace(packet))
    }

    pub fn dispatch(&mut self, now: u64, mut apply: impl FnMut(&[u8])) {
        while let Some((index, sample, _)) = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.pending)
            .map(|(index, slot)| {
                (
                    index,
                    slot.packet
                        .as_ref()
                        .expect("pending packet")
                        .at
                        .dsp_sample(),
                    self.next_serial.wrapping_sub(slot.serial),
                )
            })
            .filter(|(_, sample, _)| *sample <= now)
            .min_by_key(|(_, sample, age)| (*sample, std::cmp::Reverse(*age)))
        {
            let slot = &mut self.slots[index];
            slot.packet.as_ref().expect("pending packet").at.trigger();
            apply(
                slot.packet
                    .as_ref()
                    .expect("pending packet")
                    .message
                    .as_bytes(),
            );
            self.pending_bytes -= slot
                .packet
                .as_ref()
                .expect("pending packet")
                .message
                .as_bytes()
                .len() as u64;
            slot.pending = false;
            self.pending -= 1;
            self.late = self.late.saturating_add(u64::from(sample < now));
        }
    }

    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.pending = false;
        }
        self.pending = 0;
        self.pending_bytes = 0;
    }
}

pub trait PacketInternal: Sized {
    fn prepare(
        length: usize,
        at: ScheduledTime,
        memory: &acacia_audio_core::AudioMemory,
        build: impl FnOnce() -> Result<MidiMessage, acacia_audio_core::AudioError>,
    ) -> Result<Self, acacia_audio_core::AudioError>;
}

impl PacketInternal for Packet {
    fn prepare(
        length: usize,
        at: ScheduledTime,
        memory: &acacia_audio_core::AudioMemory,
        build: impl FnOnce() -> Result<MidiMessage, acacia_audio_core::AudioError>,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, length as u64)?;
        Ok(Self {
            message: build()?,
            at,
            _storage: storage,
        })
    }
}
