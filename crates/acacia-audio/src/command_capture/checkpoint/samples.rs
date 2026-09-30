use super::*;
use crate::mixer::state::{ActiveVoice, VoiceSampleSource};
use crate::{RecordedSource, VoiceId};
use std::sync::OnceLock;

type Captured = (VoiceId, Arc<[f32]>);

#[derive(Debug)]
pub(crate) struct Samples {
    sender: crossbeam_channel::Sender<Captured>,
    receiver: crossbeam_channel::Receiver<Captured>,
    saved: OnceLock<Vec<Captured>>,
}

impl Samples {
    pub(super) fn new() -> Self {
        let (sender, receiver) =
            crossbeam_channel::bounded(crate::mixer::voice_table::MAX_VIRTUAL_VOICES * 2);
        Self {
            sender,
            receiver,
            saved: OnceLock::new(),
        }
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> Option<usize> {
        mixer
            .active_voices
            .slots()
            .iter()
            .flatten()
            .chain(
                mixer
                    .scheduled_voices
                    .slots()
                    .iter()
                    .flatten()
                    .map(|value| &value.voice),
            )
            .try_fold(0usize, |bytes, voice| {
                let length = Self::pcm(voice).map_or(0, |samples| samples.len());
                bytes.checked_add(length.checked_mul(std::mem::size_of::<f32>())?)
            })
    }

    fn pcm(voice: &ActiveVoice) -> Option<&Arc<[f32]>> {
        match &voice.sample_source {
            VoiceSampleSource::Buffer(samples) => Some(samples),
            VoiceSampleSource::Granular(source) => Some(source.capture_data()),
            _ => None,
        }
    }

    pub(crate) fn capture(&self, voice: &ActiveVoice) -> bool {
        Self::pcm(voice).is_none_or(|samples| {
            self.sender
                .try_send((voice.id, Arc::clone(samples)))
                .is_ok()
        })
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        let samples = self
            .saved
            .get_or_init(|| self.receiver.try_iter().collect());
        let mut samples = samples.iter();
        for saved in state
            .active
            .iter_mut()
            .chain(&mut state.scheduled)
            .flatten()
        {
            let destination = match &mut saved.voice.playback.source {
                RecordedSource::Buffer { samples, .. }
                | RecordedSource::Granular { samples, .. } => samples,
                _ => continue,
            };
            let Some((id, data)) = samples.next() else {
                return false;
            };
            if *id != saved.voice.playback.voice_id || !destination.is_empty() {
                return false;
            }
            *destination = data.to_vec();
        }
        samples.next().is_none()
    }
}
