use crate::runtime_control::AudioRuntimeControl;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use acacia_audio_clock::transport::RuntimeReceiver;
use acacia_audio_mixer::mixer::reclaim::{ReclaimReceiver, drain_reclaims};
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::mixer::state::{MixerEngine, MixerEngineInternal};
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_voice::voice::monitor::delivery::DeliveryQueue;
use std::sync::{Arc, atomic::Ordering};

const BLOCKS: usize = 2;

#[cfg(feature = "test-support")]
pub mod counters;

#[cfg(not(feature = "test-support"))]
mod counters;

#[cfg(feature = "test-support")]
pub mod manual;

#[cfg(not(feature = "test-support"))]
mod manual;

#[cfg(feature = "test-support")]
pub mod storage;

#[cfg(not(feature = "test-support"))]
mod storage;
struct Block {
    samples: Box<[f32]>,
    playback: acacia_audio_voice::voice::monitor::delivery::PlaybackBatch,
    frames: usize,
    start: u64,
    generation: u64,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

pub(super) struct PreparedConsumer {
    pub(super) mix_layout: Arc<acacia_audio_mixer::state::prepared_layout::PreparedLayout>,
    ready: rtrb::Consumer<Box<Block>>,
    recycled: rtrb::Producer<Box<Block>>,
    current: Option<Box<Block>>,
    clock: Arc<DspClock>,
    control: AudioRuntimeControl,
    counters: Arc<counters::FrameCounters>,
    channels: usize,
    min_frames: usize,
    wake: super::worker::RenderWake,
    _queues: Arc<acacia_audio_core::memory::MemoryReservation>,
}
pub(super) struct RenderProducer {
    pub(super) wake: super::worker::RenderWake,
    activated: bool,
    mixer: MixerEngine,
    resources: acacia_audio_mixer::mixer::control::RenderResources,
    commands: RuntimeReceiver<RuntimeAudioCommand>,
    reclaims: ReclaimReceiver,
    control: AudioRuntimeControl,
    generation: u64,
    pending_command: Option<RuntimeAudioCommand>,
    ready: rtrb::Producer<Box<Block>>,
    recycled: rtrb::Consumer<Box<Block>>,
    #[expect(
        clippy::vec_box,
        reason = "the same allocated blocks move through the device queues without allocation or destruction in the callback"
    )]
    free: Vec<Box<Block>>,
    clock: Arc<DspClock>,
    counters: Arc<counters::FrameCounters>,
    max_frames: usize,
    channels: usize,
    delivery: DeliveryQueue,
    _queues: Arc<acacia_audio_core::memory::MemoryReservation>,
    _free_storage: acacia_audio_core::memory::MemoryReservation,
}

impl RenderProducer {
    pub(super) fn new(
        mut mixer: MixerEngine,
        commands: RuntimeReceiver<RuntimeAudioCommand>,
        reclaims: ReclaimReceiver,
        control: AudioRuntimeControl,
        block_frames: usize,
        max_frames: usize,
        channels: usize,
    ) -> Result<(Self, PreparedConsumer, Arc<DspClock>), acacia_audio_core::AudioError> {
        // Callback capacity must not reduce the resolved producer block size.
        let max_frames = max_frames.max(block_frames).max(1);
        let mut storage = storage::Storage::new(&control.memory, max_frames, channels, BLOCKS, BLOCKS)?;
        let mut free = Vec::with_capacity(BLOCKS);
        for _ in 0..BLOCKS {
            free.push(storage.block());
        }
        let clock = mixer.clock_handle();
        mixer.prepare_render(
            acacia_audio_core::RenderLimits::new(max_frames, channels),
            clock.sample_rate(),
        )?;
        let resources = mixer.render_resources()?;
        let mix_layout = Arc::clone(&resources.mix_layout);
        mixer.clock = Arc::new(clock.render_clock());
        let delivery = DeliveryQueue::new(&control.memory)?;
        mixer.defer_publications(delivery.clone());
        let (ready, ready_rx) = rtrb::RingBuffer::new(BLOCKS);
        let (recycled_tx, recycled) = rtrb::RingBuffer::new(BLOCKS);
        let counters = counters::FrameCounters::new(block_frames.clamp(1, max_frames), max_frames, &control.memory)?;
        let wake = super::worker::RenderWake::new(&control.memory)?;
        let consumer = PreparedConsumer {
            wake: wake.clone(),
            mix_layout,
            ready: ready_rx,
            recycled: recycled_tx,
            current: None,
            clock: Arc::clone(&clock),
            control: control.clone(),
            counters: counters.clone(),
            channels,
            min_frames: block_frames.max(1),
            _queues: storage.queues.clone(),
        };
        let generation = control.current_generation();
        let producer = Self {
            wake,
            activated: false,
            mixer,
            resources,
            commands,
            reclaims,
            control,
            generation,
            pending_command: None,
            ready,
            recycled,
            free,
            clock: Arc::clone(&clock),
            counters,
            max_frames,
            channels,
            delivery,
            _queues: storage.queues,
            _free_storage: storage.free,
        };
        Ok((producer, consumer, clock))
    }

    pub(super) fn activate(&mut self) {
        self.activated = true;
    }

    #[cfg(test)]
    pub(in crate::output) fn master_volume(&self) -> f32 {
        self.mixer.master_volume
    }

    pub(super) fn publish_output(&mut self, output: &Arc<super::OutputAccess>) {
        self.activate();
        let waker = self.wake.waker();
        self.control.set_render_waker(waker.clone());
        self.control.updates.set_waker(waker.clone());
        self.clock.set_waker(Some(waker));
        crate::session::Session::for_clock(&self.clock).set_render_wake(Some(self.wake.downgrade()));
        self.control.set_render_resources(self.resources.clone());
        self.control.set_output_access(output);
        if !self.clock.manual_output() {
            self.report_latency();
        }
    }

    fn drain(&mut self) -> (usize, bool) {
        let consumed = self.clock.current_samples();
        if self.generation != self.control.current_generation() {
            self.delivery.retire(consumed);
            self.mixer.clock = Arc::new(self.clock.render_clock());
        }
        self.delivery.set_consumed(consumed);
        drain_reclaims(&self.reclaims);
        // Recover admitted publication capacity before dispatch. A stop or pause
        // must be able to reuse a consumed block's storage under a tight budget.
        while let Ok(mut block) = self.recycled.pop() {
            self.delivery.recycle(&mut block.playback);
            self.free.push(block);
        }
        super::drain_runtime_commands(
            &mut self.mixer,
            &mut self.commands,
            &self.control,
            &mut self.generation,
            &mut self.pending_command,
        )
    }

    fn render_block(&mut self, frames: usize) -> Result<bool, acacia_audio_core::AudioError> {
        if self.free.is_empty() || self.ready.is_full() {
            return Ok(false);
        }
        self.mixer.prepare_delivery_render(frames)?;
        let mut block = self.free.pop().expect("checked free block");
        // An underrun advances device time without moving the source playhead.
        let now = self.clock.current_samples();
        let rendered = self.mixer.clock.current_samples();
        if now > rendered {
            self.mixer.advance_clock(now - rendered);
        }
        block.start = self.mixer.clock.current_samples();
        block.frames = frames;
        block.generation = self.generation;
        self.mixer.render(
            &mut block.samples[..frames * self.channels],
            frames,
            self.channels,
            self.clock.sample_rate(),
        );
        self.mixer.clock.advance_rendered(frames as u64);
        self.delivery.take(&mut block.playback);
        if let Err(rtrb::PushError::Full(block)) = self.ready.push(block) {
            self.free.push(block);
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn pump(&mut self) -> super::mode::PumpWait {
        // Candidates may warm their own DSP/PCM, but only the installed output
        // may consume runtime updates or publish onto the inherited clock.
        let (applied, blocked_on_reclaim) = if self.activated { self.drain() } else { (0, false) };
        let next_wait = if blocked_on_reclaim {
            super::mode::PumpWait::Backoff
        } else if applied >= super::MAX_COMMANDS_PER_PUMP {
            super::mode::PumpWait::Immediate
        } else {
            super::mode::PumpWait::Indefinite
        };
        let callback_frames = self.counters.requested_frames.load(Ordering::Relaxed);
        let block_frames = callback_frames.clamp(1, self.max_frames);
        let target_blocks = callback_frames
            .saturating_mul(BLOCKS)
            .div_ceil(block_frames)
            .clamp(1, self.ready.buffer().capacity());
        if self.clock.is_paused() {
            self.report_latency();
            return next_wait;
        }
        for _ in 0..target_blocks {
            if self.ready.buffer().capacity() - self.ready.slots() >= target_blocks {
                break;
            }
            let frames = self
                .counters
                .requested_frames
                .load(Ordering::Relaxed)
                .clamp(1, self.max_frames);
            if !matches!(self.render_block(frames), Ok(true)) {
                break;
            }
        }
        self.report_latency();
        next_wait
    }

    fn report_latency(&self) {
        if !self.activated {
            return;
        }
        let queued = self
            .mixer
            .clock
            .current_samples()
            .saturating_sub(self.clock.current_samples());
        self.clock.set_output_latency_frames(
            queued
                .saturating_add(self.counters.device_frames.load(Ordering::Relaxed) as u64)
                .saturating_add(self.counters.host_delay_frames.load(Ordering::Relaxed)),
        );
    }

    /// Called by the producer's owner with the device consumer suspended.
    /// Grow transport storage without changing the mixer's DSP block limits,
    /// live effect state or queued playback publications.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn prepare_callback(
        &mut self,
        consumer: &mut PreparedConsumer,
        frames: usize,
    ) -> Result<(), acacia_audio_core::AudioError> {
        let frames = frames.max(1);
        let capacity = frames
            .div_ceil(self.max_frames)
            .checked_mul(BLOCKS)
            .and_then(|blocks| blocks.checked_add(1))
            .ok_or(acacia_audio_core::AudioError::InvalidParameter {
                name: "output transport",
                reason: "callback capacity exceeds the addressable range",
            })?;
        let old_capacity = self.ready.buffer().capacity();
        if capacity > old_capacity {
            // Reserve the complete overlap before moving queued PCM or publications.
            let mut storage = storage::Storage::new(
                &self.control.memory,
                self.max_frames,
                self.channels,
                capacity,
                capacity - old_capacity,
            )?;
            let (mut ready, incoming) = rtrb::RingBuffer::new(capacity);
            let (recycled, returned) = rtrb::RingBuffer::new(capacity);
            let mut free = Vec::with_capacity(capacity);
            for _ in old_capacity..capacity {
                free.push(storage.block());
            }
            while let Ok(block) = consumer.ready.pop() {
                if let Err(rtrb::PushError::Full(_)) = ready.push(block) {
                    unreachable!("larger prepared queue");
                }
            }
            free.append(&mut self.free);
            while let Ok(mut block) = self.recycled.pop() {
                block.playback.finish();
                free.push(block);
            }
            self.ready = ready;
            consumer.ready = incoming;
            self.recycled = returned;
            consumer.recycled = recycled;
            self.free = free;
            self._free_storage = storage.free;
            consumer._queues = storage.queues.clone();
            self._queues = storage.queues;
        }
        self.counters
            .requested_frames
            .store(frames.max(consumer.min_frames), Ordering::Relaxed);
        self.pump();
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn larger_callback(&self) -> Option<usize> {
        let frames = self.counters.requested_frames.load(Ordering::Relaxed);
        (frames > self.max_frames
            && frames
                .div_ceil(self.max_frames)
                .saturating_mul(BLOCKS)
                .saturating_add(1)
                > self.ready.buffer().capacity())
        .then_some(frames)
    }
}

impl Drop for RenderProducer {
    fn drop(&mut self) {
        self.delivery.retire(self.clock.current_samples());
        if self.activated {
            self.clock.set_waker(None);
            crate::session::Session::for_clock(&self.clock).set_render_wake(None);
            self.clock.set_output_latency_frames(0);
            self.mixer.reset_runtime_generation();
        }
        drain_reclaims(&self.reclaims);
    }
}

impl PreparedConsumer {
    pub(super) fn clock(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }

    /// Retire blocks outside the active timeline without consuming silence.
    fn select_block(&mut self, sample: u64) -> bool {
        loop {
            if self.current.is_none() {
                self.current = self.ready.pop().ok();
            }
            let Some(block) = &self.current else {
                return false;
            };
            if block.generation == self.control.current_generation()
                && sample < block.start.saturating_add(block.frames as u64)
            {
                return true;
            }
            if self.recycled.is_abandoned() {
                return false;
            }
            let block = self.current.take().expect("current prepared block");
            if let Err(rtrb::PushError::Full(block)) = self.recycled.push(block) {
                self.current = Some(block);
                return false;
            }
            self.wake.notify();
        }
    }

    pub(super) fn is_paused(&self) -> bool {
        self.clock.is_paused()
    }

    pub(super) fn generation(&self) -> u64 {
        self.control.current_generation()
    }

    pub(super) fn request_frames(&self, frames: usize, device_frames: usize) {
        let requested = frames.max(self.min_frames);
        let previous = self.counters.requested_frames.swap(requested, Ordering::Relaxed);
        self.counters.device_frames.store(device_frames, Ordering::Relaxed);
        if requested > previous {
            self.wake.notify();
        }
    }

    pub(super) fn set_host_delay(&self, delay: std::time::Duration) {
        let frames = (delay.as_secs_f64() * f64::from(self.clock.sample_rate())).ceil() as u64;
        self.counters.host_delay_frames.store(frames, Ordering::Relaxed);
    }

    /// Read filter lookahead without publishing playback or advancing the clock.
    pub(super) fn peek(&mut self, output: &mut [f32]) -> usize {
        output.fill(0.0);
        let frames = output.len() / self.channels;
        let start = self.clock.current_samples();
        let generation = self.control.current_generation();
        let mut copied = 0;
        let mut copy = |block: &Block| {
            if block.generation != generation {
                return;
            }
            let begin = start.max(block.start);
            let end = start
                .saturating_add(frames as u64)
                .min(block.start.saturating_add(block.frames as u64));
            if end <= begin {
                return;
            }
            let count = (end - begin) as usize;
            let destination = (begin - start) as usize * self.channels;
            let source = (begin - block.start) as usize * self.channels;
            output[destination..destination + count * self.channels]
                .copy_from_slice(&block.samples[source..source + count * self.channels]);
            copied += count;
        };
        if let Some(block) = &self.current {
            copy(block);
        }
        if let Ok(chunk) = self.ready.read_chunk(self.ready.slots()) {
            let (first, second) = chunk.as_slices();
            for block in first.iter().chain(second) {
                copy(block);
            }
            // Dropping an uncommitted chunk leaves all blocks in the queue.
        }
        frames.saturating_sub(copied)
    }

    pub(super) fn commit(&mut self, frames: usize) -> usize {
        self.consume(None, frames)
    }
    /// Copy already rendered PCM. Returns the number of output frames whose
    /// producer missed its deadline. No DSP, allocation, destruction or locks.
    pub(super) fn render(&mut self, output: &mut [f32]) -> usize {
        output.fill(0.0);
        let frames = output.len() / self.channels;
        self.request_frames(frames, frames);
        self.consume(Some(output), frames)
    }

    fn consume(&mut self, mut output: Option<&mut [f32]>, frames: usize) -> usize {
        if self.clock.is_paused() {
            return 0;
        }
        let start = self.clock.current_samples();
        let mut written = 0;
        let mut missing = 0;
        let mut returned = false;
        while written < frames {
            let sample = start.saturating_add(written as u64);
            if !self.select_block(sample) {
                missing += frames - written;
                break;
            }
            let block = self.current.as_mut().expect("selected prepared block");
            if sample < block.start {
                let gap = (block.start - sample).min((frames - written) as u64) as usize;
                written += gap;
                missing += gap;
                continue;
            }
            let offset = (sample - block.start) as usize;
            let count = (block.frames - offset).min(frames - written);
            if let Some(output) = output.as_deref_mut() {
                output[written * self.channels..(written + count) * self.channels]
                    .copy_from_slice(&block.samples[offset * self.channels..(offset + count) * self.channels]);
            }
            block.playback.consume(sample, sample.saturating_add(count as u64));
            written += count;
            if offset + count == block.frames && !self.recycled.is_abandoned() {
                let block = self.current.take().expect("consumed prepared block");
                if let Err(rtrb::PushError::Full(block)) = self.recycled.push(block) {
                    self.current = Some(block);
                } else {
                    returned = true;
                }
            }
        }
        self.clock.advance_rendered(frames as u64);
        if returned || missing != 0 {
            self.wake.notify();
        }
        missing
    }
}

#[cfg(test)]
#[path = "../tests/output/prepared.rs"]
pub(crate) mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/transport_memory.rs"]
#[cfg(feature = "test-support")]
pub mod memory_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/output/transport_memory.rs"]
#[cfg(not(feature = "test-support"))]
mod memory_tests;
