use super::*;
test_access! {

pub(crate) struct ReplayCapture {
    consumer: memory::Consumer,
    shared: Arc<CaptureShared>,
    layout: acacia_audio_core::SpeakerLayout,
    sample_rate: u32,
    format: AudioCaptureFormat,
    memory: acacia_audio_core::AudioMemory,
}
}

impl ReplayCapture {
    pub(crate) fn new(
        layout: &acacia_audio_core::SpeakerLayout,
        sample_rate: u32,
        options: &AudioCaptureOptions,
        capacity: usize,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(CaptureTap, Self), AudioError> {
        let (tap, consumer) = pair(layout, sample_rate, options, capacity, Some(memory))?;
        let output = Self {
            consumer,
            shared: Arc::clone(&tap.shared),
            layout: layout.clone(),
            sample_rate,
            format: options.format,
            memory: memory.clone(),
        };
        Ok((tap, output))
    }

    pub(crate) fn export(&mut self, path: &Path) -> Result<AudioCaptureStatus, AudioError> {
        let reservation = memory::writer(Some(&self.memory), 0, self.layout.channels())?;
        let (mut writer, order) =
            wave::create(path, &self.layout, self.sample_rate, self.format, None)?;
        let count = self.consumer.slots();
        let chunk = self
            .consumer
            .read_chunk(count)
            .expect("offline replay owns the completed capture");
        let (first, second) = chunk.as_slices();
        write_samples(&mut writer, first, self.format, &order).map_err(wav_error)?;
        write_samples(&mut writer, second, self.format, &order).map_err(wav_error)?;
        writer.finalize().map_err(wav_error)?;
        let frames = (count / order.len()) as u64;
        drop(order);
        drop(reservation);
        Ok(AudioCaptureStatus {
            frames,
            dropped_frames: self.shared.dropped_frames.load(Ordering::Acquire),
            finished: true,
            ..Default::default()
        })
    }
}
