use super::fade::resolve_fade;
use super::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioConcurrencySettings;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_mixer::{AudioConcurrencyDucking, AudioConcurrencyRule, AudioConcurrencySettings, AudioDuckingMode};

impl FromFfi<FfiAudioConcurrencySettings> for AudioConcurrencySettings {
    fn from_ffi(raw: FfiAudioConcurrencySettings) -> Result<Self, AudioError> {
        let rule = match raw.rule {
            0 => AudioConcurrencyRule::PreventNew,
            1 => AudioConcurrencyRule::StopOldest,
            2 => AudioConcurrencyRule::StopFarthestThenPreventNew,
            3 => AudioConcurrencyRule::StopFarthestThenOldest,
            4 => AudioConcurrencyRule::StopLowestPriority,
            5 => AudioConcurrencyRule::StopQuietest,
            6 => AudioConcurrencyRule::StopLowestPriorityThenPreventNew,
            _ => return Err(AudioError::InvalidEvent("invalid concurrency rule".into())),
        };
        if raw.limit_to_owner > 1 || raw.reserved != 0 || raw.duck_can_recover > 1 || raw.duck_reserved != 0 {
            return Err(AudioError::InvalidEvent("invalid concurrency flags".into()));
        }
        let mode = match raw.duck_mode {
            0 => AudioDuckingMode::Age,
            1 => AudioDuckingMode::Distance,
            2 => AudioDuckingMode::Priority,
            _ => return Err(AudioError::InvalidEvent("invalid ducking mode".into())),
        };
        let settings = Self::default()
            .with_max_count(raw.max_count)
            .with_retrigger_seconds(raw.retrigger_seconds)
            .with_steal_fade(resolve_fade(raw.steal_fade_seconds, raw.steal_fade_shape)?)
            .with_rule(rule)
            .with_limit_to_owner(raw.limit_to_owner != 0)
            .with_ducking(
                AudioConcurrencyDucking::default()
                    .with_volume_scale(raw.duck_volume_scale)
                    .with_attack_seconds(raw.duck_attack_seconds)
                    .with_recovery_seconds(raw.duck_recovery_seconds)
                    .with_mode(mode)
                    .with_can_recover(raw.duck_can_recover != 0),
            );
        settings.validate()?;
        Ok(settings)
    }
}

impl IntoFfi<FfiAudioConcurrencySettings> for AudioConcurrencySettings {
    fn into_ffi(self) -> FfiAudioConcurrencySettings {
        let settings = self;
        FfiAudioConcurrencySettings {
            max_count: settings.max_count,
            retrigger_seconds: settings.retrigger_seconds,
            steal_fade_seconds: settings.steal_fade.seconds,
            rule: settings.rule as u8,
            limit_to_owner: u8::from(settings.limit_to_owner),
            steal_fade_shape: settings.steal_fade.shape as u8,
            reserved: 0,
            duck_volume_scale: settings.ducking.volume_scale,
            duck_attack_seconds: settings.ducking.attack_seconds,
            duck_recovery_seconds: settings.ducking.recovery_seconds,
            duck_mode: settings.ducking.mode as u8,
            duck_can_recover: u8::from(settings.ducking.can_recover),
            duck_reserved: 0,
        }
    }
}
