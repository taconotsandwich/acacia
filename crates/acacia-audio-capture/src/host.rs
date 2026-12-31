use super::*;
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::AudioSpeakerLayout;
use acacia_audio_source_graph::definition::{AudioSourceGraphDefinition, SourceGraphNode, SourceGraphNodeKind};
use std::collections::BTreeMap;
pub trait Rehost {
    type Projected<T: ControlHost>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T>;
}
impl<X: Rehost> Rehost for Vec<X> {
    type Projected<T: ControlHost> = Vec<X::Projected<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        self.into_iter().map(Rehost::rehost::<T>).collect()
    }
}
impl<X: Rehost> Rehost for Option<X> {
    type Projected<T: ControlHost> = Option<X::Projected<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        self.map(Rehost::rehost::<T>)
    }
}
impl<X: Rehost> Rehost for Box<X> {
    type Projected<T: ControlHost> = Box<X::Projected<T>>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        Box::new((*self).rehost::<T>())
    }
}

mod commands;

mod nodes;

mod documents;
