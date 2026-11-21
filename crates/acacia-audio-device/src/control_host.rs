#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceHost;
impl acacia_audio_mixer::ports::ControlHost for DeviceHost {
    type State = crate::AudioState;
}
