use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_mixer::midi::decoder::MidiDecoder;
use rtrb::{Consumer, Producer as RingProducer, RingBuffer};

struct Slot {
    info: MidiInputEventInfo,
    bytes: Vec<u8>,
}
test_access! {

pub(crate) struct Producer {
    runtime: Runtime,
    decoder: MidiDecoder,
    free: Consumer<Slot>,
    ready: RingProducer<Slot>,
    shared: Arc<Shared>,
}
}

pub(super) struct Reader {
    runtime: Runtime,
    free: RingProducer<Slot>,
    ready: Consumer<Slot>,
    held: Option<Slot>,
    pub(super) shared: Arc<Shared>,
}

pub(super) fn channel(
    audio: &AudioState,
    options: MidiInputOptions,
) -> Result<(Producer, Reader), AudioError> {
    options.validate()?;
    let runtime = Runtime::new(audio)?;
    let capacity = u64::from(options.capacity);
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<Shared>() as u64
        + 2 * acacia_audio_core::memory::arc_storage_bytes::<RingBuffer<Slot>>() as u64
        + 2 * capacity * size_of::<Slot>() as u64
        + (capacity + 1) * u64::from(options.max_message_bytes);
    let storage = audio
        .memory()
        .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes)?;
    let shared = Arc::new(Shared {
        messages: AtomicU64::new(0),
        malformed: AtomicU64::new(0),
        oversized: AtomicU64::new(0),
        partial_bytes: AtomicU64::new(0),
        dropped: AtomicU64::new(0),
        buffered_bytes: AtomicU64::new(0),
        closed: AtomicBool::new(false),
        _storage: storage,
    });
    let (mut free_tx, free_rx) = RingBuffer::new(options.capacity as usize);
    let (ready_tx, ready_rx) = RingBuffer::new(options.capacity as usize);
    for _ in 0..options.capacity {
        assert!(
            free_tx
                .push(Slot {
                    info: Default::default(),
                    bytes: Vec::with_capacity(options.max_message_bytes as usize)
                })
                .is_ok()
        );
    }
    Ok((
        Producer {
            runtime: runtime.clone(),
            shared: shared.clone(),
            decoder: MidiDecoder::new(options.max_message_bytes as usize)?,
            free: free_rx,
            ready: ready_tx,
        },
        Reader {
            runtime,
            shared,
            free: free_tx,
            ready: ready_rx,
            held: None,
        },
    ))
}

impl Producer {
    test_access! {
        pub(crate) fn push(&mut self, timestamp_micros: u64, bytes: &[u8]) {
            if !self.runtime.active() || self.shared.closed.load(Ordering::Acquire) {
                return;
            }
            let info = MidiInputEventInfo {
                timestamp_micros,
                dsp_sample: self.runtime.clock.current_samples(),
                clock_paused: self.runtime.clock.is_paused(),
                byte_count: 0,
            };
            let shared = &self.shared;
            let free = &mut self.free;
            let ready = &mut self.ready;
            self.decoder.push(bytes, |message| {
                let Ok(mut slot) = free.pop() else {
                    shared.dropped.fetch_add(1, Ordering::Relaxed);
                    return;
                };
                slot.bytes.extend_from_slice(message);
                slot.info = MidiInputEventInfo {
                    byte_count: message.len() as u32,
                    ..info
                };
                shared
                    .buffered_bytes
                    .fetch_add(message.len() as u64, Ordering::Relaxed);
                // Each free slot reserves one position in ready; only this producer
                // publishes slots, and the reader returns each slot exactly once.
                assert!(ready.push(slot).is_ok());
            });
            let status = self.decoder.status();
            shared.messages.store(status.messages, Ordering::Relaxed);
            shared.malformed.store(status.malformed, Ordering::Relaxed);
            shared.oversized.store(status.oversized, Ordering::Relaxed);
            shared
                .partial_bytes
                .store(status.partial_bytes as u64, Ordering::Relaxed);
        }
    }
}

impl Drop for Producer {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
    }
}

impl Reader {
    pub fn status(&self) -> MidiInputStatus {
        MidiInputStatus {
            decoder: MidiDecoderStatus {
                messages: self.shared.messages.load(Ordering::Relaxed),
                malformed: self.shared.malformed.load(Ordering::Relaxed),
                oversized: self.shared.oversized.load(Ordering::Relaxed),
                partial_bytes: self.shared.partial_bytes.load(Ordering::Relaxed) as usize,
            },
            dropped: self.shared.dropped.load(Ordering::Relaxed),
            buffered: (self.ready.slots() + usize::from(self.held.is_some())) as u32,
            buffered_bytes: self.shared.buffered_bytes.load(Ordering::Relaxed),
            closed: self.shared.closed.load(Ordering::Acquire),
            runtime_active: self.runtime.active(),
            connected: false,
            last_error: None,
        }
    }

    pub fn next_message_bytes(&mut self) -> usize {
        if self.held.is_none() {
            self.held = self.ready.pop().ok();
        }
        self.held.as_ref().map_or(0, |slot| slot.bytes.len())
    }

    pub fn read(&mut self, output: &mut [u8]) -> Result<Option<MidiInputEventInfo>, AudioError> {
        let count = self.next_message_bytes();
        if count == 0 {
            return Ok(None);
        }
        if output.len() < count {
            return Err(super::super::invalid("MIDI input destination is too short"));
        }
        let slot = self.held.take().expect("message was peeked");
        output[..count].copy_from_slice(&slot.bytes);
        let info = slot.info;
        self.recycle(slot);
        Ok(Some(info))
    }

    pub fn poll(&mut self) -> Option<MidiInputEvent> {
        if self.next_message_bytes() == 0 {
            return None;
        }
        let slot = self.held.take().expect("message was peeked");
        let event = MidiInputEvent {
            info: slot.info,
            message: MidiMessage::new(&slot.bytes).expect("decoder emits complete messages"),
        };
        self.recycle(slot);
        Some(event)
    }

    fn recycle(&mut self, mut slot: Slot) {
        self.shared
            .buffered_bytes
            .fetch_sub(slot.bytes.len() as u64, Ordering::Relaxed);
        slot.bytes.clear();
        // A reader-held slot cannot already be in the free ring.
        assert!(self.free.push(slot).is_ok());
    }
}

#[cfg(test)]
#[path = "../../tests/midi/input.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../../tests/midi/input_memory.rs"]
pub(crate) mod memory_tests;
