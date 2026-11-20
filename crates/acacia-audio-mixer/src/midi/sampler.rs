use super::file::cursor::Cursor;
use crate::midi::sampler::options::MidiSamplerOptionsInternal;
use crate::{MidiDecoder, MidiFileEventKind, MidiFileTimeline, MidiSampleBank};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;

#[cfg(feature = "test-support")]
pub mod channel;
#[cfg(not(feature = "test-support"))]
mod channel;
#[cfg(feature = "test-support")]
pub mod engine;
#[cfg(not(feature = "test-support"))]
mod engine;
#[cfg(feature = "test-support")]
pub mod envelope;
#[cfg(not(feature = "test-support"))]
mod envelope;
#[cfg(feature = "test-support")]
pub mod monitor;
#[cfg(not(feature = "test-support"))]
mod monitor;
#[cfg(feature = "test-support")]
pub mod note;
#[cfg(not(feature = "test-support"))]
mod note;
pub mod options;
pub mod queue;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
pub(crate) mod recording;
pub use monitor::{MidiSamplerMonitor, MidiSamplerStatus};
pub use options::MidiSamplerOptions;

pub struct Sampler {
    #[cfg(feature = "test-support")]
    pub engine: engine::Engine,
    #[cfg(not(feature = "test-support"))]
    engine: engine::Engine,
    decoder: MidiDecoder,
    cursor: Option<Cursor>,
    elapsed: u64,
    keyed_off: bool,
    file_ended: bool,
    options: MidiSamplerOptions,
    queue: queue::Queue,
    monitor: MidiSamplerMonitor,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl std::fmt::Debug for Sampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sampler")
            .field("options", &self.options)
            .field("elapsed", &self.elapsed)
            .field("active_notes", &self.engine.active())
            .finish()
    }
}

impl Sampler {
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn message(&mut self, bytes: &[u8]) {
            if !self.keyed_off {
                self.decoder
                    .push(bytes, |message| self.engine.message(message));
            }
        }
    }

    test_access! {

        pub(crate) fn sample(&mut self, dsp_sample: u64, playback_rate: f32) -> [f32; 2] {
            if !self.keyed_off {
                self.dispatch_file();
                // File events precede live input on the same sample, so a live
                // controller can override the file's value deterministically.
                if !self.file_ended {
                    self.queue
                        .dispatch(dsp_sample, |message| self.engine.message(message));
                }
            }
            let sample = self.engine.sample(playback_rate);
            self.elapsed = self.elapsed.saturating_add(1);
            sample
        }
    }

    fn dispatch_file(&mut self) {
        if let Some(cursor) = &mut self.cursor {
            while let Ok(Some(due)) = cursor.peek() {
                if due.offset > self.elapsed {
                    break;
                }
                if due.iteration != cursor.iteration {
                    self.engine.reset();
                    self.decoder.reset();
                }
                let timed = cursor.timeline.event(due.index).expect("MIDI event");
                match &timed.event.kind {
                    MidiFileEventKind::Channel(message) => self.engine.message(message.as_bytes()),
                    MidiFileEventKind::SystemExclusive {
                        starts_message,
                        data,
                    } => {
                        if *starts_message {
                            self.decoder
                                .push(&[0xf0], |message| self.engine.message(message));
                        }
                        self.decoder
                            .push(data, |message| self.engine.message(message));
                    }
                    MidiFileEventKind::Meta { .. } => {}
                }
                cursor.accept(due);
            }
            if cursor.finished() && !self.file_ended {
                self.engine.all_off();
                self.queue.clear();
                self.file_ended = true;
            }
        }
    }
    test_access! {
        pub(crate) fn elapsed(&self) -> u64 {
            self.elapsed
        }
    }

    test_access! {

        pub(crate) fn key_off(&mut self) {
            self.keyed_off = true;
            self.queue.clear();
            self.engine.all_off();
        }
    }

    test_access! {
        pub(crate) fn finished(&self) -> bool {
            (self.keyed_off || self.file_ended) && self.engine.active() == 0
        }
    }

    test_access! {

        pub(crate) fn set_looping(&mut self, value: bool) -> Result<(), AudioError> {
            self.cursor
                .as_mut()
                .ok_or_else(|| invalid("live sampler has no file timeline"))?
                .set_looping(value)?;
            self.options.looping = value;
            Ok(())
        }
    }

    pub(crate) fn enqueue(
        &mut self,
        packet: queue::Packet,
    ) -> Result<Option<queue::Packet>, queue::Packet> {
        if self.keyed_off
            || self.file_ended
            || packet.message.as_bytes().len() > self.options.max_message_bytes as usize
        {
            self.queue.rejected = self.queue.rejected.saturating_add(1);
            return Err(packet);
        }
        self.queue.push(packet)
    }

    pub(crate) fn clear_messages(&mut self) {
        self.queue.clear();
    }
    pub(crate) fn sample_rate(&self) -> u32 {
        self.engine.rate
    }
    test_access! {

        pub(crate) fn publish(&self) {
            let counters = self.engine.counters;
            let decoder = self.decoder.status();
            self.monitor.publish(MidiSamplerStatus {
                position_frames: self
                    .cursor
                    .as_ref()
                    .map_or(self.elapsed, |cursor| cursor.position(self.elapsed)),
                loop_count: self.cursor.as_ref().map_or(0, |cursor| cursor.iteration),
                active_notes: self.engine.active(),
                pending_messages: self.queue.pending,
                messages: counters.messages,
                unsupported_messages: counters.unsupported,
                malformed_messages: decoder.malformed,
                oversized_messages: decoder.oversized,
                stolen_notes: counters.stolen,
                dropped_notes: counters.dropped,
                unmapped_notes: counters.unmapped,
                rejected_messages: self.queue.rejected,
                late_messages: self.queue.late,
            });
        }
    }
}
test_access! {

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "MIDI sampler",
        reason,
    }
}
}

pub trait SamplerInternal: Sized {
    fn bind_monitor(&mut self, monitor: MidiSamplerMonitor);

    fn monitor(&self) -> MidiSamplerMonitor;

    fn new(
        memory: &acacia_audio_core::AudioMemory,
        bank: MidiSampleBank,
        timeline: Option<MidiFileTimeline>,
        rate: u32,
        options: MidiSamplerOptions,
    ) -> Result<Box<Self>, AudioError>;

    fn options(&self) -> MidiSamplerOptions;

    fn seek_file(&mut self, frame: u64, playback_rate: f32) -> Result<(), AudioError>;
}

impl SamplerInternal for Sampler {
    fn bind_monitor(&mut self, monitor: MidiSamplerMonitor) {
        self.monitor = monitor;
    }

    fn monitor(&self) -> MidiSamplerMonitor {
        self.monitor.clone()
    }

    fn new(
        memory: &acacia_audio_core::AudioMemory,
        bank: MidiSampleBank,
        timeline: Option<MidiFileTimeline>,
        rate: u32,
        options: MidiSamplerOptions,
    ) -> Result<Box<Self>, AudioError> {
        options.validate_timeline(timeline.as_ref(), rate)?;
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            size_of::<Self>() as u64 + u64::from(options.max_message_bytes),
        )?;
        let mut cursor = timeline.map(Cursor::new);
        if options.looping {
            cursor.as_mut().expect("validated file").set_looping(true)?;
        }
        Ok(Box::new(Self {
            engine: engine::Engine::new(
                memory,
                bank,
                rate,
                options.max_voices,
                options.drum_channels,
                options.device_id,
            )?,
            decoder: MidiDecoder::new(options.max_message_bytes as usize)?,
            cursor,
            elapsed: 0,
            keyed_off: false,
            file_ended: false,
            queue: queue::Queue::new(options.queue, memory)?,
            options,
            monitor: MidiSamplerMonitor::new(memory)?,
            _storage: storage,
        }))
    }

    fn options(&self) -> MidiSamplerOptions {
        self.options
    }

    fn seek_file(&mut self, frame: u64, playback_rate: f32) -> Result<(), AudioError> {
        let cursor = self
            .cursor
            .as_ref()
            .ok_or_else(|| invalid("live sampler has no file timeline"))?;
        if frame > cursor.timeline.duration_frames() || self.elapsed != 0 {
            return Err(invalid(
                "seek preparation requires a fresh sampler and a position within the file",
            ));
        }
        while self.elapsed < frame {
            self.dispatch_file();
            let next = self
                .cursor
                .as_ref()
                .expect("file cursor")
                .peek()?
                .map_or(frame, |due| due.offset.min(frame));
            debug_assert!(next > self.elapsed);
            self.engine.advance(next - self.elapsed, playback_rate);
            self.elapsed = next;
        }
        Ok(())
    }
}
