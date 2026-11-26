use super::{ActiveVoice, MixerEngine};
use acacia_audio_analysis::AudioAnalyzer;

impl MixerEngine {
    pub fn checkpoint_voices(&self) -> impl Iterator<Item = &ActiveVoice> {
        self.active_voices
            .slots()
            .iter()
            .flatten()
            .chain(
                self.scheduled_voices
                    .slots()
                    .iter()
                    .flatten()
                    .map(|entry| &entry.voice),
            )
            .chain(
                self.transitions
                    .iter()
                    .flatten()
                    .flat_map(|group| group.voices.iter().flatten()),
            )
    }

    pub fn checkpoint_voices_mut(&mut self) -> impl Iterator<Item = &mut ActiveVoice> {
        self.active_voices
            .slots_mut()
            .iter_mut()
            .flatten()
            .chain(
                self.scheduled_voices
                    .slots_mut()
                    .iter_mut()
                    .flatten()
                    .map(|entry| &mut entry.voice),
            )
            .chain(
                self.transitions
                    .iter_mut()
                    .flatten()
                    .flat_map(|group| group.voices.iter_mut().flatten()),
            )
    }

    pub fn checkpoint_transitions(&self) -> &[Option<Box<crate::command::VoiceTransition>>] {
        &self.transitions
    }

    pub fn checkpoint_compensation(
        &self,
    ) -> Option<&crate::mixer::compensation::LatencyCompensation> {
        self.compensation.as_deref()
    }

    pub fn checkpoint_analyzers(&self) -> impl Iterator<Item = &dyn AudioAnalyzer> {
        self.graph
            .buses
            .iter()
            .flat_map(|bus| bus.analyzers.iter().flatten())
            .chain(
                self.checkpoint_voices()
                    .flat_map(|voice| voice.pcm.iter().flatten()),
            )
            .map(Box::as_ref)
    }

    pub fn checkpoint_analyzers_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut (dyn AudioAnalyzer + 'static)> {
        self.graph
            .buses
            .iter_mut()
            .flat_map(|bus| bus.analyzers.iter_mut().flatten())
            .chain(
                self.active_voices
                    .slots_mut()
                    .iter_mut()
                    .flatten()
                    .chain(
                        self.scheduled_voices
                            .slots_mut()
                            .iter_mut()
                            .flatten()
                            .map(|entry| &mut entry.voice),
                    )
                    .chain(
                        self.transitions
                            .iter_mut()
                            .flatten()
                            .flat_map(|group| group.voices.iter_mut().flatten()),
                    )
                    .flat_map(|voice| voice.pcm.iter_mut().flatten()),
            )
            .map(Box::as_mut)
    }
}
