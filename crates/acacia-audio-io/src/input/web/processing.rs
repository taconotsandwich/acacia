use acacia_audio_core::AudioError;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingCapabilities,
    input::processing::AudioInputProcessingMode, input::processing::AudioInputProcessingOptions,
    input::processing::AudioInputProcessingState, input::processing::AudioInputProcessingStatus,
};

pub(crate) fn capabilities() -> Result<AudioInputProcessingCapabilities, AudioError> {
    let media = web_sys::window()
        .ok_or_else(|| {
            AudioError::Device("input processing needs the browser main thread".to_string())
        })?
        .navigator()
        .media_devices()
        .map_err(|error| AudioError::Device(super::describe(&error)))?;
    let supported = media.get_supported_constraints();
    Ok(AudioInputProcessingCapabilities {
        echo_cancellation: supported.get_echo_cancellation().unwrap_or(false),
        noise_suppression: supported.get_noise_suppression().unwrap_or(false),
        automatic_gain_control: supported.get_auto_gain_control().unwrap_or(false),
    })
}

fn constraint(mode: AudioInputProcessingMode) -> web_sys::ConstrainBooleanParameters {
    let constraint = web_sys::ConstrainBooleanParameters::new();
    match mode {
        AudioInputProcessingMode::Disabled => constraint.set_ideal(false),
        AudioInputProcessingMode::Preferred => constraint.set_ideal(true),
        AudioInputProcessingMode::Required => constraint.set_exact(true),
        AudioInputProcessingMode::RequireDisabled => constraint.set_exact(false),
    }
    constraint
}

pub(super) fn apply(audio: &web_sys::MediaTrackConstraints, options: AudioInputProcessingOptions) {
    audio
        .set_echo_cancellation_constrain_boolean_parameters(&constraint(options.echo_cancellation));
    audio
        .set_noise_suppression_constrain_boolean_parameters(&constraint(options.noise_suppression));
    audio.set_auto_gain_control_constrain_boolean_parameters(&constraint(
        options.automatic_gain_control,
    ));
}
test_access! {

fn state(enabled: Option<bool>) -> AudioInputProcessingState {
    match enabled {
        Some(true) => AudioInputProcessingState::Enabled,
        Some(false) => AudioInputProcessingState::Disabled,
        None => AudioInputProcessingState::Unknown,
    }
}
}
test_access! {

pub(super) fn status(stream: &web_sys::MediaStream) -> AudioInputProcessingStatus {
    let Some(track) = super::tracks(stream).into_iter().next() else {
        return AudioInputProcessingStatus::default();
    };
    let settings = track.get_settings();
    AudioInputProcessingStatus {
        echo_cancellation: state(settings.get_echo_cancellation()),
        noise_suppression: state(settings.get_noise_suppression()),
        automatic_gain_control: state(settings.get_auto_gain_control()),
    }
}
}
