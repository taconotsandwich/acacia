use super::*;
use acacia_audio_effects::AudioEffectConfig;

fn low_pass(parameters: Vec<(usize, AudioEffectParameterValue<'static>)>) -> AudioEffectPreset {
    AudioEffectPreset {
        parameters,
        ..AudioEffectConfig::LowPass {
            cutoff: 1_000.0,
            q: 0.7,
        }
        .into()
    }
}

/// The cutoff and q each parameter starts at.
fn initial(preset: &AudioEffectPreset) -> [f32; 2] {
    let parameters = preset.resolve_parameters(None).unwrap();
    let descriptors = parameters.descriptors();
    std::array::from_fn(
        |index| match preset.initial_value(index, &descriptors[index]).unwrap() {
            AudioEffectParameterValue::Float(value) => value,
            other => panic!("parameter {index} is {other:?}"),
        },
    )
}

#[test]
fn each_parameter_starts_at_its_own_last_edit_or_its_configured_value() {
    let edited = low_pass(vec![
        (0, AudioEffectParameterValue::Float(2_000.0)),
        (1, AudioEffectParameterValue::Float(2.0)),
    ]);
    assert_eq!(initial(&edited), [2_000.0, 2.0]);
    let one_edit = low_pass(vec![(1, AudioEffectParameterValue::Float(2.0))]);
    assert_eq!(initial(&one_edit), [1_000.0, 2.0]);
    let repeated = low_pass(vec![
        (0, AudioEffectParameterValue::Float(1_500.0)),
        (0, AudioEffectParameterValue::Float(2_000.0)),
    ]);
    assert_eq!(initial(&repeated), [2_000.0, 0.7]);
}
