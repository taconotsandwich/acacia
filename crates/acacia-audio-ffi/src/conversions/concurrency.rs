use super::fade::resolve_fade;
use super::{FromFfi, IntoFfi};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::{ConcurrencyDucking, ConcurrencyRule, ConcurrencySettings, DuckingMode};
use acacia_scripting_core::FfiAudioConcurrencySettings;

impl FromFfi<FfiAudioConcurrencySettings> for ConcurrencySettings {
    fn from_ffi(raw: FfiAudioConcurrencySettings) -> Result<Self, AudioError> {
        let rule = match raw.rule {
            0 => ConcurrencyRule::PreventNew,
            1 => ConcurrencyRule::StopOldest,
            2 => ConcurrencyRule::StopFarthestThenPreventNew,
            3 => ConcurrencyRule::StopFarthestThenOldest,
            4 => ConcurrencyRule::StopLowestPriority,
            5 => ConcurrencyRule::StopQuietest,
            6 => ConcurrencyRule::StopLowestPriorityThenPreventNew,
            _ => return Err(AudioError::InvalidEvent("invalid concurrency rule".into())),
        };
        if raw.limit_to_owner > 1
            || raw.reserved != 0
            || raw.duck_can_recover > 1
            || raw.duck_reserved != 0
        {
            return Err(AudioError::InvalidEvent("invalid concurrency flags".into()));
        }
        let mode = match raw.duck_mode {
            0 => DuckingMode::Age,
            1 => DuckingMode::Distance,
            2 => DuckingMode::Priority,
            _ => return Err(AudioError::InvalidEvent("invalid ducking mode".into())),
        };
        let settings = Self {
            max_count: raw.max_count,
            retrigger_seconds: raw.retrigger_seconds,
            steal_fade: resolve_fade(raw.steal_fade_seconds, raw.steal_fade_shape)?,
            rule,
            limit_to_owner: raw.limit_to_owner != 0,
            ducking: ConcurrencyDucking {
                volume_scale: raw.duck_volume_scale,
                attack_seconds: raw.duck_attack_seconds,
                recovery_seconds: raw.duck_recovery_seconds,
                mode,
                can_recover: raw.duck_can_recover != 0,
            },
        };
        settings.validate()?;
        Ok(settings)
    }
}

impl IntoFfi<FfiAudioConcurrencySettings> for ConcurrencySettings {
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
