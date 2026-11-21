use super::*;

impl<H: ControlHost> Rehost for SourceGraphNodeKind<H> {
    type Projected<T: ControlHost> = SourceGraphNodeKind<T>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        match self {
            Self::Input {
                name,
                signal,
                default,
            } => SourceGraphNodeKind::<T>::Input {
                name,
                signal,
                default,
            },
            Self::Constant { value } => SourceGraphNodeKind::<T>::Constant { value },
            Self::Oscillator { options } => SourceGraphNodeKind::<T>::Oscillator { options },
            Self::Clip {
                clip,
                channels,
                looping,
                autoplay,
            } => SourceGraphNodeKind::<T>::Clip {
                clip,
                channels,
                looping,
                autoplay,
            },
            Self::Granular {
                clip,
                options,
                autoplay,
            } => SourceGraphNodeKind::<T>::Granular {
                clip,
                options,
                autoplay,
            },
            Self::Effect { effect, channels } => {
                SourceGraphNodeKind::<T>::Effect { effect, channels }
            }
            Self::Gain { channels, gain } => SourceGraphNodeKind::<T>::Gain { channels, gain },
            Self::Mix { channels, inputs } => SourceGraphNodeKind::<T>::Mix { channels, inputs },
            Self::Math { operation } => SourceGraphNodeKind::<T>::Math { operation },
            Self::Greater => SourceGraphNodeKind::<T>::Greater,
            Self::Select { signal } => SourceGraphNodeKind::<T>::Select { signal },
            Self::Delay { signal, frames } => SourceGraphNodeKind::<T>::Delay { signal, frames },
            Self::OnStart => SourceGraphNodeKind::<T>::OnStart,
            Self::Interval { seconds } => SourceGraphNodeKind::<T>::Interval { seconds },
            Self::TriggerMerge { inputs } => SourceGraphNodeKind::<T>::TriggerMerge { inputs },
            Self::TriggerGate => SourceGraphNodeKind::<T>::TriggerGate,
            Self::SampleHold { initial } => SourceGraphNodeKind::<T>::SampleHold { initial },
            Self::Wind { options } => SourceGraphNodeKind::<T>::Wind { options },
            Self::Modal { options } => SourceGraphNodeKind::<T>::Modal { options },
        }
    }
}

impl<H: ControlHost> Rehost for SourceGraphNode<H> {
    type Projected<T: ControlHost> = SourceGraphNode<T>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        SourceGraphNode {
            id: self.id,
            kind: self.kind.rehost::<T>(),
        }
    }
}

impl<H: ControlHost> Rehost for SourceGraphDefinition<H> {
    type Projected<T: ControlHost> = SourceGraphDefinition<T>;
    fn rehost<T: ControlHost>(self) -> Self::Projected<T> {
        SourceGraphDefinition {
            nodes: self.nodes.rehost::<T>(),
            connections: self.connections,
            outputs: self.outputs,
        }
    }
}
