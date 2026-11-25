use crate::RecordedAnalyzer;

impl<D> crate::MixerCheckpoint<D> {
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
