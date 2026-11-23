use acacia_audio_core::AudioError;
use acacia_audio_mixer::input::processing::AudioInputProcessingVerificationInternal;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingMode as Mode,
    input::processing::AudioInputProcessingOptions as Options,
};
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingState as State,
    input::processing::AudioInputProcessingStatus as Status,
};
test_access! {

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Processor {
    Remote,
    Voice { gain: bool },
}
}

test_access! {

/// Some hosts expose bypass but cannot report AGC. Preserve the independently
/// confirmed controls instead of inventing a value for the unsupported one.
pub(crate) fn voice_status(bypass: Option<u32>, gain: Option<u32>) -> Status {
    let processing = match bypass {
        Some(0) => State::Enabled,
        Some(_) => State::Disabled,
        None => State::Unknown,
    };
    Status {
        echo_cancellation: processing,
        noise_suppression: processing,
        automatic_gain_control: match (bypass, gain) {
            (Some(0), Some(0)) => State::Disabled,
            (Some(0), Some(_)) => State::Enabled,
            (Some(0) | None, _) => State::Unknown,
            (Some(_), _) => State::Disabled,
        },
    }
}
}

impl Processor {
    test_access! {
        pub(crate) fn status(self, hardware_echo: State) -> Status {
            match self {
                Self::Remote => Status {
                    echo_cancellation: hardware_echo,
                    noise_suppression: State::Disabled,
                    automatic_gain_control: State::Disabled,
                },
                Self::Voice { gain } => Status {
                    echo_cancellation: State::Enabled,
                    noise_suppression: State::Enabled,
                    automatic_gain_control: if gain {
                        State::Enabled
                    } else {
                        State::Disabled
                    },
                },
            }
        }
    }
}
test_access! {

/// Ordered native choices. Hard requirements always win; explicit on preferences
/// win over default off requests. Equal choices use the least processing.
pub(crate) fn candidates(
    options: &[Options],
    hardware_echo: State,
    voice_allowed: bool,
) -> Result<Vec<Processor>, AudioError> {
    let mut choices = Vec::new();
    for processor in [
        Processor::Remote,
        Processor::Voice { gain: false },
        Processor::Voice { gain: true },
    ] {
        let wants = |mode| matches!(mode, Mode::Preferred | Mode::Required);
        if let Processor::Voice { gain } = processor
            && (!options.iter().any(|options| {
                wants(options.echo_cancellation)
                    || wants(options.noise_suppression)
                    || wants(options.automatic_gain_control)
            }) || (gain
                && !options
                    .iter()
                    .any(|options| wants(options.automatic_gain_control))))
        {
            continue;
        }
        if !voice_allowed && processor != Processor::Remote {
            continue;
        }
        let status = processor.status(hardware_echo);
        if options
            .iter()
            .any(|options| options.verify(status).is_err())
        {
            continue;
        }
        let score: usize = options
            .iter()
            .map(|options| {
                [
                    (options.echo_cancellation, status.echo_cancellation),
                    (options.noise_suppression, status.noise_suppression),
                    (
                        options.automatic_gain_control,
                        status.automatic_gain_control,
                    ),
                ]
                .into_iter()
                .filter(|(mode, state)| *mode == Mode::Preferred && *state == State::Enabled)
                .count()
            })
            .sum();
        choices.push((processor, score));
    }
    choices.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
    if choices.is_empty() {
        return Err(AudioError::InvalidParameter {
            name: "processing",
            reason: "Apple shared input processing cannot satisfy all required settings",
        });
    }
    Ok(choices
        .into_iter()
        .map(|(processor, _)| processor)
        .collect())
}
}

test_access! {

/// VoiceProcessingIO needs echo cancellation for required noise suppression or
/// gain control. Reserve that session-wide requirement before touching hardware.
pub(crate) fn session_preference(options: &[Options]) -> Result<bool, AudioError> {
    let preference = super::shared_echo_preference(options.iter().copied().map(echo_requirement))?;
    candidates(
        options,
        if preference {
            State::Enabled
        } else {
            State::Disabled
        },
        !options
            .iter()
            .any(|options| options.echo_cancellation == Mode::RequireDisabled),
    )?;
    Ok(preference)
}
}

test_access! {

pub(crate) fn echo_requirement(options: Options) -> Mode {
    if options.echo_cancellation == Mode::RequireDisabled {
        Mode::RequireDisabled
    } else if options.noise_suppression == Mode::Required
        || options.automatic_gain_control == Mode::Required
    {
        Mode::Required
    } else {
        options.echo_cancellation
    }
}
}

#[cfg(test)]
#[path = "../../tests/input/apple_processing.rs"]
mod tests;
