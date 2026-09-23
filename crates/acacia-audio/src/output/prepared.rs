use crate::{
    AudioConfig, DspClock,
    mixer::{
        MixerEngine,
        reclaim::{ReclaimReceiver, drain_reclaims},
    },
    state::{AudioRuntimeControl, RuntimeAudioCommand},
    transport::RuntimeReceiver,
    voice::monitor::delivery::DeliveryQueue,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const BLOCKS: usize = 2;

struct Block {
    samples: Box<[f32]>,
    playback: crate::voice::monitor::delivery::PlaybackBatch,
    frames: usize,
    start: u64,
    generation: u64,
}

pub(super) struct PreparedConsumer {
    ready: rtrb::Consumer<Box<Block>>,
    recycled: rtrb::Producer<Box<Block>>,
    current: Option<Box<Block>>,
    clock: Arc<DspClock>,
    control: AudioRuntimeControl,
    requested_frames: Arc<AtomicUsize>,
    channels: usize,
}

pub(super) struct RenderProducer {
    mixer: MixerEngine,
    commands: RuntimeReceiver,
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
    requested_frames: Arc<AtomicUsize>,
    max_frames: usize,
    channels: usize,
    delivery: DeliveryQueue,
}

impl RenderProducer {
    pub(super) fn new(
        mut mixer: MixerEngine,
        commands: RuntimeReceiver,
        reclaims: ReclaimReceiver,
        control: AudioRuntimeControl,
        config: &AudioConfig,
        max_frames: usize,
        channels: usize,
    ) -> (Self, PreparedConsumer, Arc<DspClock>) {
        // A fixed device quantum (128 frames on AudioWorklet) must not reduce
        // the configured producer block size and its scheduling headroom.
        let max_frames = max_frames.max(config.buffer_size as usize).max(1);
        mixer.prepare_render(
            crate::RenderLimits::new(max_frames, channels),
            config.sample_rate,
        );
        control.set_render_resources(&mixer);
        let clock = mixer.clock_handle();
        mixer.clock = Arc::new(clock.render_clock());
        let delivery = DeliveryQueue::default();
        mixer.defer_publications(delivery.clone());
        let (ready, ready_rx) = rtrb::RingBuffer::new(BLOCKS);
        let (recycled_tx, recycled) = rtrb::RingBuffer::new(BLOCKS);
        let requested_frames = Arc::new(AtomicUsize::new(
            (config.buffer_size as usize).clamp(1, max_frames),
        ));
        let consumer = PreparedConsumer {
            ready: ready_rx,
            recycled: recycled_tx,
            current: None,
            clock: Arc::clone(&clock),
            control: control.clone(),
            requested_frames: Arc::clone(&requested_frames),
            channels,
        };
        let producer = Self {
            mixer,
            commands,
            reclaims,
            control,
            generation: 0,
            pending_command: None,
            ready,
            recycled,
            free: (0..BLOCKS)
                .map(|_| {
                    Box::new(Block {
                        samples: vec![0.0; max_frames * channels].into_boxed_slice(),
                        playback: Default::default(),
                        frames: 0,
                        start: 0,
                        generation: 0,
                    })
                })
                .collect(),
            clock: Arc::clone(&clock),
            requested_frames,
            max_frames,
            channels,
            delivery,
        };
        (producer, consumer, clock)
    }

    pub(super) fn pump(&mut self) {
        let consumed = self.clock.current_samples();
        if self.generation != self.control.current_generation() {
            self.delivery.retire(consumed);
            self.mixer.clock = Arc::new(self.clock.render_clock());
        }
        self.delivery.set_consumed(consumed);
        drain_reclaims(&self.reclaims);
        super::drain_runtime_commands(
            &mut self.mixer,
            &mut self.commands,
            &self.control,
            &mut self.generation,
            &mut self.pending_command,
        );
        while let Ok(block) = self.recycled.pop() {
            let mut block = block;
            block.playback.finish();
            self.free.push(block);
        }
        let callback_frames = self.requested_frames.load(Ordering::Relaxed);
        let queued = BLOCKS * callback_frames.clamp(1, self.max_frames);
        self.clock
            .set_output_latency_frames((queued + callback_frames) as u64);
        if self.clock.is_paused() {
            return;
        }
        for _ in 0..BLOCKS {
            let Some(mut block) = self.free.pop() else {
                break;
            };
            if self.ready.is_full() {
                self.free.push(block);
                break;
            }
            // If the producer missed a device deadline, keep scheduling on the
            // device timeline. Source playheads still advance only when rendered.
            let now = self.clock.current_samples();
            let rendered = self.mixer.clock.current_samples();
            if now > rendered {
                self.mixer.advance_clock(now - rendered);
            }
            block.start = self.mixer.clock.current_samples();
            block.frames = self
                .requested_frames
                .load(Ordering::Relaxed)
                .clamp(1, self.max_frames);
            block.generation = self.generation;
            self.mixer.render(
                &mut block.samples[..block.frames * self.channels],
                block.frames,
                self.channels,
                self.clock.sample_rate(),
            );
            self.mixer.clock.advance_rendered(block.frames as u64);
            self.delivery.take(&mut block.playback);
            if let Err(rtrb::PushError::Full(block)) = self.ready.push(block) {
                self.free.push(block);
                break;
            }
        }
    }
}

impl Drop for RenderProducer {
    fn drop(&mut self) {
        self.clock.set_output_latency_frames(0);
        self.mixer.reset_runtime_generation();
        self.delivery.retire(self.clock.current_samples());
        drain_reclaims(&self.reclaims);
    }
}

impl PreparedConsumer {
    /// Copy already rendered PCM. Returns the number of output frames whose
    /// producer missed its deadline. No DSP, allocation, destruction or locks.
    pub(super) fn render(&mut self, output: &mut [f32]) -> usize {
        output.fill(0.0);
        let frames = output.len() / self.channels;
        self.requested_frames
            .fetch_max(frames.max(1), Ordering::Relaxed);
        if self.clock.is_paused() {
            return 0;
        }
        let start = self.clock.current_samples();
        let mut written = 0;
        let mut missing = 0;
        while written < frames {
            if self.current.is_none() {
                self.current = self.ready.pop().ok();
            }
            let Some(block) = &mut self.current else {
                missing += frames - written;
                break;
            };
            let sample = start.saturating_add(written as u64);
            if block.generation != self.control.current_generation()
                || sample >= block.start.saturating_add(block.frames as u64)
            {
                let block = self.current.take().expect("current prepared block");
                if self.recycled.is_abandoned() {
                    self.current = Some(block);
                    missing += frames - written;
                    break;
                }
                if let Err(rtrb::PushError::Full(block)) = self.recycled.push(block) {
                    self.current = Some(block);
                    missing += frames - written;
                    break;
                }
                continue;
            }
            if sample < block.start {
                let gap = (block.start - sample).min((frames - written) as u64) as usize;
                written += gap;
                missing += gap;
                continue;
            }
            let offset = (sample - block.start) as usize;
            let count = (block.frames - offset).min(frames - written);
            output[written * self.channels..(written + count) * self.channels].copy_from_slice(
                &block.samples[offset * self.channels..(offset + count) * self.channels],
            );
            block
                .playback
                .consume(sample, sample.saturating_add(count as u64));
            written += count;
            if offset + count == block.frames && !self.recycled.is_abandoned() {
                let block = self.current.take().expect("consumed prepared block");
                if let Err(rtrb::PushError::Full(block)) = self.recycled.push(block) {
                    self.current = Some(block);
                }
            }
        }
        self.clock.advance_rendered(frames as u64);
        missing
    }
}

#[cfg(test)]
#[path = "../tests/output/prepared.rs"]
mod tests;
