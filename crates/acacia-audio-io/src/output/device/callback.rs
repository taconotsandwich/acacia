use super::*;

impl DeviceConsumer {
    test_access! {
        #[cfg(any(
            any(test, feature = "test-support"),
            target_os = "ios",
            target_arch = "wasm32"
        ))]
        pub(super) fn render(
            &self,
            port: u64,
            adapter: &mut convert::FormatAdapter,
            output: &mut [f32],
        ) -> usize {
            output.fill(0.0);
            self.with_current(
                port,
                output.len() / usize::from(adapter.destination.channels),
                |playback| adapter.render(&mut playback.consumer, &mut playback.cursor, output),
            )
        }
    }

    pub(super) fn with_current(
        &self,
        port: u64,
        frames: usize,
        render: impl FnOnce(&mut Playback) -> usize,
    ) -> usize {
        if !self.current(port) {
            return 0;
        }
        let mut playback = match self.consumer.try_lock() {
            Ok(playback) => playback,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
            Err(TryLockError::WouldBlock) => return frames,
        };
        if !self.current(port) {
            return 0;
        }
        render(&mut playback)
    }

    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    pub(super) fn render_pcm(
        &self,
        port: u64,
        adapter: &mut convert::FormatAdapter,
        pcm: &mut crate::device_pcm::DevicePcm,
        data: &mut cpal::Data,
        timestamp: cpal::OutputStreamTimestamp,
    ) -> usize {
        let frames = data.len() / usize::from(adapter.destination.channels);
        let mut rendered = false;
        let missing = self.with_current(port, frames, |Playback { consumer, cursor }| {
            rendered = true;
            consumer.set_host_delay(timestamp.playback.duration_since(timestamp.callback));
            let phase = cursor.phase(consumer.generation());
            let missing = pcm.output(data, |output| adapter.render(consumer, cursor, output));
            // Conversion may split a callback into smaller chunks. The producer
            // and latency estimate need the entire device buffer, not its tail.
            adapter.request_frames(consumer, phase, frames);
            missing
        });
        if !rendered {
            pcm.output(data, |output| {
                output.fill(0.0);
                0
            });
        }
        missing
    }
}
