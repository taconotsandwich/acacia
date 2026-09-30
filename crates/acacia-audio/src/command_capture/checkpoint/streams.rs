use super::*;
use crate::command_capture::{observations::InputCaptureBuffer, stream::StreamTrace};
use crate::mixer::state::VoiceSampleSource;

#[derive(Debug)]
pub(super) struct Streams {
    input: Arc<InputCaptureBuffer>,
    retired: crossbeam_channel::Sender<StreamTrace>,
    _retained: crossbeam_channel::Receiver<StreamTrace>,
}

impl Streams {
    pub(super) fn new(input: Arc<InputCaptureBuffer>) -> Self {
        let (retired, retained) =
            crossbeam_channel::bounded(crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 4);
        Self {
            input,
            retired,
            _retained: retained,
        }
    }

    pub(super) fn attach(&self, mixer: &mut MixerEngine) -> bool {
        for voice in mixer.active_voices.slots_mut().iter_mut().flatten().chain(
            mixer
                .scheduled_voices
                .slots_mut()
                .iter_mut()
                .flatten()
                .map(|voice| &mut voice.voice),
        ) {
            if let VoiceSampleSource::Stream(stream) = &mut voice.sample_source
                && !self.attach_source(stream)
            {
                return false;
            }
            if let Some(stream) = &mut voice.release_source
                && !self.attach_source(stream)
            {
                return false;
            }
        }
        true
    }

    fn attach_source(&self, source: &mut crate::voice::stream::StreamingVoiceSource) -> bool {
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
