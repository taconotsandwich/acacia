use crate::AudioAttenuationMode;

pub(super) fn model() -> AudioAttenuationMode {
    AudioAttenuationMode::Custom {
        curve: vec![(0.0, 1.0).into(), (10.0, 0.25).into(), (20.0, 0.0).into()],
    }
}
