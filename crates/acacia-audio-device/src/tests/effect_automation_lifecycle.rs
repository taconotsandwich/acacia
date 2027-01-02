use super::*;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
#[cfg(feature = "convolution")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::{
    effects::AudioEffectParameterInfo, effects::AudioEffectParameterValue, effects::AudioEffectProcessor,
};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_voice::voice::preset::AudioPreset;

#[test]
fn effect_clock_cancellation_and_replacement_preserve_snapshot_restoration() {
    for deactivate_first in [false, true] {
        let mut h = Harness::gain(true);
        let handle = h.schedule(0, &[point(0, -3.0)]).unwrap();
        h.mixer
            .register_snapshot(
                &AudioSnapshot::new("quiet")
                    .with_priority(1)
                    .with_bus_volumes(vec![])
                    .with_effect_params(vec![("Master".into(), h.effect.slot() as u8, 0, -12.0)])
                    .with_fade_in_seconds(0.0)
                    .with_fade_out_seconds(0.0),
            )
            .unwrap();
        h.mixer.activate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
        h.mixer.update_snapshots().unwrap();
        h.set(0, 6.0);
        assert!((h.sample() - 0.1 * db(-3.0)).abs() < 1e-6);
        if deactivate_first {
            h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
            h.mixer.update_snapshots().unwrap();
            assert!((h.sample() - 0.1 * db(-3.0)).abs() < 1e-6);
        }
        h.cancel(handle).unwrap();
        assert!((h.sample() - 0.1 * db(if deactivate_first { 6.0 } else { -12.0 })).abs() < 1e-6);
        if !deactivate_first {
            let handle = h.schedule(0, &[point(0, -3.0)]).unwrap();
            h.replace_gain();
            assert!(h.points(handle).is_err());
            assert!((h.sample() - 0.1 * db(-12.0)).abs() < 1e-6);
            h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
            h.mixer.update_snapshots().unwrap();
            assert!((h.sample() - 0.1 * db(2.0)).abs() < 1e-6);
        }
    }
}

#[test]
#[cfg(feature = "convolution")]
fn impulse_reload_preserves_clock_curves_and_underlying_edits() {
    for bus in [false, true] {
        let config = AudioEffectConfig::for_kind(AudioEffectKind::ConvolutionReverb).unwrap();
        let mut h = Harness::new(bus, config, &[0.1; 4], true);
        let curve = h.schedule(0, &[point(0, 0.25), point(16, 0.75)]).unwrap();
        h.sample();
        h.set(0, 0.125);
        let impulse = AudioClip::buffered(Arc::from([0.0]), 1000, 1, 1, 0.001);
        if bus {
            h.mixer.set_impulse_response(h.effect, &impulse)
        } else {
            h.audio.set_impulse_response(h.effect, &impulse)
        }
        .unwrap();
        assert_eq!(h.points(curve).unwrap(), &[point(0, 0.25), point(16, 0.75)]);
        let mut out = [0.0; 20];
        h.render(&mut out);
        for (frame, sample) in out.iter().enumerate() {
            let wet = 0.25 + (frame + 1).min(16) as f32 / 32.0;
            assert!((sample - 0.1 * (1.0 - wet)).abs() < 1e-6, "{bus} {frame}: {sample}");
        }
        h.cancel(curve).unwrap();
        assert!((h.sample() - 0.0875).abs() < 1e-6);
    }
}

#[test]
fn replacing_a_voice_preset_invalidates_effect_curves() {
    let mut h = Harness::gain(false);
    let handle = h.schedule(0, &[point(0, -6.0)]).unwrap();
    h.sample();
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                effects: vec![AudioEffectConfig::Gain { gain_db: 2.0 }.into()],
                ..Default::default()
            },
        )
        .unwrap();
    assert!(h.cancel(handle).is_err());
    assert!((h.sample() - 0.1 * db(2.0)).abs() < 1e-6);
}

struct Custom {
    params: Vec<AudioEffectParameterInfo>,
    values: [f32; 12],
    enabled: bool,
    mode: i32,
}

impl Custom {
    fn new() -> Self {
        let mut params = vec![
            acacia_audio_effects::engine::boolean_parameter("enabled", false),
            acacia_audio_effects::engine::integer_parameter("mode", 0, 4, 0),
        ];
        for index in 0..12 {
            params.push(AudioEffectParameterInfo::from_shape(
                format!("gain{index}"),
                acacia_audio_effects::effects::AudioEffectParameterShape::Float {
                    min: 0.0,
                    max: 2.0,
                    default: 1.0,
                },
            ));
        }
        Self {
            params,
            values: [1.0; 12],
            enabled: false,
            mode: 0,
        }
    }
}

impl AudioEffectProcessor for Custom {
    fn process(
        &mut self,
        buffer: &mut [f32],
        _: usize,
        _: usize,
        _: u32,
        _sidechain: Option<acacia_audio_effects::effects::AudioEffectSidechain<'_>>,
    ) {
        for value in buffer {
            *value *= self.values[11];
        }
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn name(&self) -> &str {
        "custom"
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
    fn params(&self) -> &[AudioEffectParameterInfo] {
        &self.params
    }
    fn param(&self, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        match index {
            0 => Some(self.enabled.into()),
            1 => Some(self.mode.into()),
            _ => self.values.get(index - 2).map(|v| (*v).into()),
        }
    }
    fn set_param(&mut self, index: usize, value: AudioEffectParameterValue<'_>) -> bool {
        let Some(parameter) = self.params.get(index) else {
            return false;
        };
        let Ok(value) = acacia_audio_effects::engine::clamp_value(parameter, value) else {
            return false;
        };
        match value {
            AudioEffectParameterValue::Boolean(v) if index == 0 => self.enabled = v,
            AudioEffectParameterValue::Integer(v) if index == 1 => self.mode = v,
            AudioEffectParameterValue::Float(v) if index >= 2 => self.values[index - 2] = v,
            _ => return false,
        }
        true
    }
}

#[test]
fn custom_float_parameters_use_the_same_clock_path_and_reject_discrete_types() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        h.effect = if bus {
            h.mixer.remove_effect(h.effect).unwrap();
            h.mixer
                .add_custom_effect(AudioBusId::MASTER, |_, _, _| Box::new(Custom::new()))
        } else {
            h.audio.remove_effect(h.effect).unwrap();
            h.audio.add_custom_effect(h.voice, |_, _, _| Box::new(Custom::new()))
        }
        .unwrap();
        h.kind = AudioEffectKind::Custom;
        assert!(h.schedule(0, &[point(0, 1.0)]).is_err());
        assert!(h.schedule(1, &[point(0, 1.0)]).is_err());
        let curve = h.schedule(13, &[point(0, 0.25)]).unwrap();
        h.set(13, 0.5);
        assert_eq!(h.sample(), 0.025);
        h.cancel(curve).unwrap();
        assert_eq!(h.sample(), 0.05);
    }
}
