use super::*;

/// Own both ends of the ordinary output transport when no device consumes it.
/// Switching back to realtime can return these same ends to their owners.
pub(crate) struct ManualRenderer {
    producer: RenderProducer,
    consumer: PreparedConsumer,
}

impl ManualRenderer {
    pub(crate) fn new(
        mixer: MixerEngine,
        commands: RuntimeReceiver,
        reclaims: ReclaimReceiver,
        control: AudioRuntimeControl,
        config: &AudioConfig,
    ) -> Self {
        let limits = mixer.render_limits();
        let (producer, consumer, _) = RenderProducer::new(
            mixer,
            commands,
            reclaims,
            control,
            config,
            limits.max_frames,
            limits.out_channels,
        );
        Self { producer, consumer }
    }

    pub(crate) fn channels(&self) -> usize {
        self.producer.channels
    }

    pub(crate) fn drain(&mut self) {
        // Manual rendering has no callback deadline. Apply the entire queued
        // batch before producing its first sample, reclaiming between batches.
        while self.producer.drain() != 0 {}
        drain_reclaims(&self.producer.reclaims);
    }

    pub(crate) fn render_into(&mut self, output: &mut [f32]) {
        assert!(output.len().is_multiple_of(self.channels()));
        output.fill(0.0);
        self.drain();
        self.producer.clock.set_output_latency_frames(0);
        if self.producer.clock.is_paused() {
            return;
        }
        let mut remaining = output;
        while !remaining.is_empty() {
            if self.producer.clock.is_paused() {
                break;
            }
            let sample = self.consumer.clock.current_samples();
            if !self.consumer.select_block(sample) {
                // Retiring stale blocks can fill the recycle queue. Reclaim
                // them before selecting again or preparing the next block.
                self.drain();
                if !self.consumer.select_block(sample) {
                    let frames = (remaining.len() / self.channels()).min(self.producer.max_frames);
                    assert!(
                        self.producer.render_block(frames),
                        "manual transport has room"
                    );
                    assert!(self.consumer.select_block(sample));
                }
            }
            let block = self.consumer.current.as_ref().expect("manual block");
            let available = if sample < block.start {
                block.start - sample
            } else {
                block.start + block.frames as u64 - sample
            };
            let frames = available.min((remaining.len() / self.channels()) as u64) as usize;
            let (chunk, rest) = remaining.split_at_mut(frames * self.channels());
            self.consumer.consume(Some(chunk), frames);
            self.drain();
            remaining = rest;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/output/manual.rs"]
mod tests;
