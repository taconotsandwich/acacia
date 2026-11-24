use acacia_audio_clock::ports::{ControlHost, NoState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixerHost;

impl ControlHost for MixerHost {
    type State = NoState;
}

pub trait GraphTag {
    type Effect;
}

impl<H> GraphTag for H {
    type Effect = crate::EffectPreset;
}
