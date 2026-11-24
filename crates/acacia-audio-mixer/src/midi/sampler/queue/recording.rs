use super::*;
use acacia_audio_clock::clock::deadline::RecordedScheduledTime;
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
test_access! {

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedQueue<P = Vec<RecordedPacket>> {
    packets: P,
    next_serial: u64,
    rejected: u64,
    late: u64,
}
}
test_access! {


#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RecordedPacket<M = MidiMessage> {
    slot: usize,
    serial: u64,
    at: RecordedScheduledTime,
    message: M,
}
}

test_access! {

pub(crate) struct BorrowedPackets<'a>(&'a Queue);
}

impl Serialize for BorrowedPackets<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.pending as usize))?;
        for (index, slot) in self
            .0
            .slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.pending)
        {
            let packet = slot.packet.as_ref().expect("pending packet");
            sequence.serialize_element(&RecordedPacket {
                slot: index,
                serial: slot.serial,
                at: (&packet.at).into(),
                message: &packet.message,
            })?;
        }
        sequence.end()
    }
}

impl Queue {
    test_access! {
        pub(in crate::midi::sampler) fn recorded(&self) -> RecordedQueue<BorrowedPackets<'_>> {
            RecordedQueue {
                packets: BorrowedPackets(self),
                next_serial: self.next_serial,
                rejected: self.rejected,
                late: self.late,
            }
        }
    }
}

impl RecordedQueue {
    test_access! {
        pub(in crate::midi::sampler) fn restore(
            self,
            queue: &mut Queue,
            options: crate::MidiSamplerOptions,
            schedule: &mut acacia_audio_clock::clock::deadline::ReplaySchedule,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<(), AudioError> {
            options.validate()?;
            let invalid = || super::super::invalid("invalid recorded MIDI input queue");
            if self.packets.len() > options.queue.capacity as usize {
                return Err(invalid());
            }
            let mut serials = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                self.packets.len(),
                memory,
                |index| Ok(self.packets[index].serial),
            )?;
            serials.sort_unstable();
            if serials.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(invalid());
            }
            for packet in self.packets {
                let bytes = packet.message.as_bytes().len();
                let Some(slot) = queue.slots.get_mut(packet.slot) else {
                    return Err(invalid());
                };
                if slot.pending
                    || bytes > options.max_message_bytes as usize
                    || queue.pending_bytes + bytes as u64 > queue.max_bytes
                {
                    return Err(invalid());
                }
                slot.pending = true;
                slot.serial = packet.serial;
                slot.packet = Some(Packet::new(
                    packet.message,
                    schedule.time(packet.at)?,
                    memory,
                )?);
                queue.pending += 1;
                queue.pending_bytes += bytes as u64;
            }
            queue.next_serial = self.next_serial;
            queue.rejected = self.rejected;
            queue.late = self.late;
            Ok(())
        }
    }
}
