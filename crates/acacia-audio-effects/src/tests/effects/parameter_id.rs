use super::*;
use crate::engine::{effect_parameter, effect_params};

#[test]
fn a_parameter_enum_names_the_kind_and_place_of_its_parameter() {
    let id = AudioEffectParameterId::from(AudioPeakingParam::GainDb);
    assert_eq!(id.kind(), AudioEffectKind::Peaking);
    assert_eq!(id.index(), 2);
    assert_eq!(effect_params(id.kind())[id.index()].name, "gain_db");
    let id = AudioEffectParameterId::from(AudioMultibandDynamicsParam::TopMix);
    assert_eq!(id.index() + 1, effect_params(AudioEffectKind::MultibandDynamics).len());
}

#[test]
fn a_parameter_is_refused_on_another_kind_of_effect() {
    let id = AudioEffectParameterId::from(AudioGainParam::GainDb);
    assert_eq!(id.index_on(AudioEffectKind::Gain).unwrap(), 0);
    assert!(matches!(
        id.index_on(AudioEffectKind::Pan),
        Err(AudioError::InvalidParameter {
            name: "effect parameter",
            ..
        })
    ));
}

#[test]
fn the_abi_code_round_trips_and_zero_names_nothing() {
    for &kind in AudioEffectKind::ALL {
        for index in [0, 1, 63, usize::from(u16::MAX)] {
            let id = effect_parameter(kind, index);
            assert_eq!(AudioEffectParameterId::from_code(id.code()).unwrap(), id);
        }
    }
    assert_eq!(AudioEffectParameterId::from(AudioLowPassParam::Cutoff).code(), 0x1_0000);
    for code in [0, 1, 0xffff, (27 + 1) << 16, u32::MAX] {
        assert!(AudioEffectParameterId::from_code(code).is_err(), "{code:#x}");
    }
}
