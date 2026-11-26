use super::*;
use acacia_audio_capture_api::StreamTrace;
use acacia_audio_capture_api::observations::InputCaptureBuffer;

#[derive(Debug)]
pub(super) struct Streams {
    input: Arc<InputCaptureBuffer>,
    retired: crossbeam_channel::Sender<StreamTrace>,
    _retained: crossbeam_channel::Receiver<StreamTrace>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Streams {
    pub(super) fn new(
        input: Arc<InputCaptureBuffer>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let capacity = acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES * 6;
        let storage = super::queue::reserve::<StreamTrace>(capacity, 0, memory)?;
        let (retired, retained) = crossbeam_channel::bounded(capacity);
        Ok(Self {
            input,
            retired,
            _retained: retained,
            _storage: storage,
        })
    }

    pub(super) fn attach(&self, mixer: &mut MixerEngine) -> bool {
        for voice in mixer.checkpoint_voices_mut() {
            if !super::super::stream::visit_voice_streams(voice, |source| {
                self.attach_source(source)
            }) {
                return false;
            }
        }
        true
    }

    fn attach_source(
        &self,
        source: &mut acacia_audio_voice::voice::stream::StreamingVoiceSource,
    ) -> bool {
        let next = StreamTrace::capture(&self.input);
        if let Some(old) = source.replace_capture_reads(Some(next))
            && let Err(error) = self.retired.try_send(old)
        {
            // Restore ownership if the retirement budget is exhausted. The
            // discarded new trace shares the input buffer retained by self.
            source.replace_capture_reads(Some(error.into_inner()));
            return false;
        }
        true
    }
}
