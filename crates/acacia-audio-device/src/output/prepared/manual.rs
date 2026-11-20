use super::*;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;

/// Own both ends of the ordinary output transport when no device consumes it.
/// Switching back to realtime can return these same ends to their owners.
#[cfg(test)]
struct ManualRenderer {
    producer: RenderProducer,
    consumer: PreparedConsumer,
}

#[cfg(test)]
impl ManualRenderer {
    pub(crate) fn drain(&mut self) {
        self.producer.drain_manual_commands();
    }

    pub(crate) fn render_into(&mut self, output: &mut [f32]) {
        self.producer
            .render_manual(&mut self.consumer, output)
            .unwrap();
    }
}

impl RenderProducer {
    pub(in crate::output) fn drain_manual_commands(&mut self) {
        // Manual rendering has no callback deadline. Apply the entire queued
        // batch before producing its first sample, reclaiming between batches.
        while self.drain() != 0 {}
        drain_reclaims(&self.reclaims);
    }

    pub(in crate::output) fn render_manual(
        &mut self,
        consumer: &mut PreparedConsumer,
        output: &mut [f32],
    ) -> Result<(), acacia_audio_core::AudioError> {
        assert!(output.len().is_multiple_of(self.channels));
        output.fill(0.0);
        self.drain_manual_commands();
        consumer.set_host_delay(std::time::Duration::ZERO);
        self.clock.set_output_latency_frames(0);
        if self.clock.is_paused() {
            return Ok(());
        }
        let mut remaining = output;
        while !remaining.is_empty() {
            if self.clock.is_paused() {
                break;
            }
            let sample = consumer.clock.current_samples();
            if !consumer.select_block(sample) {
                // Retiring stale blocks can fill the recycle queue. Reclaim
                // them before selecting again or preparing the next block.
                self.drain_manual_commands();
                if !consumer.select_block(sample) {
                    let frames = (remaining.len() / self.channels).min(self.max_frames);
                    assert!(self.render_block(frames)?, "manual transport has room");
                    assert!(consumer.select_block(sample));
                }
            }
            let block = consumer.current.as_ref().expect("manual block");
            let available = if sample < block.start {
                block.start - sample
            } else {
                block.start + block.frames as u64 - sample
            };
            let frames = available.min((remaining.len() / self.channels) as u64) as usize;
            let (chunk, rest) = remaining.split_at_mut(frames * self.channels);
            consumer.consume(Some(chunk), frames);
            self.drain_manual_commands();
            remaining = rest;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/output/manual.rs"]
pub(crate) mod tests;
