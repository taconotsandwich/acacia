use super::*;
use crate::RecordedAnalyzer;
use acacia_audio_analysis::AudioAnalyzer;

impl<D> crate::command_capture::MixerCheckpoint<D> {
    test_access! {
        pub(crate) fn analyzers(&self) -> impl Iterator<Item = &RecordedAnalyzer> {
            self.graph
                .buses
                .iter()
                .flat_map(|bus| bus.analyzers.iter().flatten())
                .chain(
                    self.voices()
                        .flat_map(|voice| voice.analyzers.iter().flatten()),
                )
        }
    }

    test_access! {

        pub(crate) fn analyzers_mut(&mut self) -> impl Iterator<Item = &mut RecordedAnalyzer> {
            self.graph
                .buses
                .iter_mut()
                .flat_map(|bus| bus.analyzers.iter_mut().flatten())
                .chain(
                    self.active
                        .iter_mut()
                        .chain(&mut self.scheduled)
                        .flatten()
                        .map(|voice| &mut voice.voice)
                        .chain(
                            self.transitions
                                .iter_mut()
                                .flatten()
                                .flat_map(|group| &mut group.voices),
                        )
                        .flat_map(|voice| voice.analyzers.iter_mut().flatten()),
                )
        }
    }
}

impl MixerEngine {
    pub(crate) fn checkpoint_analyzers(&self) -> impl Iterator<Item = &dyn AudioAnalyzer> {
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

    pub(crate) fn checkpoint_analyzers_mut(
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
