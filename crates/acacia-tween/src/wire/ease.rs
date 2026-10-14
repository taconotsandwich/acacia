use crate::{TweenCurve, TweenCurveInterpolation, TweenCurveKey, TweenEase, TweenError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum WireEase {
    BuiltIn(u8),
    Definition(EaseDefinition),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum EaseDefinition {
    BuiltIn {
        ease: u8,
    },
    InBack {
        overshoot: f32,
    },
    OutBack {
        overshoot: f32,
    },
    InOutBack {
        overshoot: f32,
    },
    InElastic {
        amplitude: f32,
        period: f32,
    },
    OutElastic {
        amplitude: f32,
        period: f32,
    },
    InOutElastic {
        amplitude: f32,
        period: f32,
    },
    Curve {
        interpolation: u8,
        keys: Vec<[f32; 4]>,
    },
}

impl WireEase {
    pub(crate) fn decode(&self) -> Result<TweenEase, TweenError> {
        let built_in = |value| {
            crate::ease::EaseKind::ALL
                .get(value as usize)
                .copied()
                .map(TweenEase::built_in)
                .ok_or(TweenError::InvalidValue)
        };
        match self {
            Self::BuiltIn(value) => built_in(*value),
            Self::Definition(definition) => match definition {
                EaseDefinition::BuiltIn { ease } => built_in(*ease),
                EaseDefinition::InBack { overshoot } => TweenEase::in_back(*overshoot),
                EaseDefinition::OutBack { overshoot } => TweenEase::out_back(*overshoot),
                EaseDefinition::InOutBack { overshoot } => TweenEase::in_out_back(*overshoot),
                EaseDefinition::InElastic { amplitude, period } => {
                    TweenEase::in_elastic(*amplitude, *period)
                }
                EaseDefinition::OutElastic { amplitude, period } => {
                    TweenEase::out_elastic(*amplitude, *period)
                }
                EaseDefinition::InOutElastic { amplitude, period } => {
                    TweenEase::in_out_elastic(*amplitude, *period)
                }
                EaseDefinition::Curve {
                    interpolation,
                    keys,
                } => {
                    let keys: Vec<_> = keys
                        .iter()
                        .map(|key| TweenCurveKey {
                            time: key[0],
                            value: key[1],
                            in_tangent: key[2],
                            out_tangent: key[3],
                        })
                        .collect();
                    Ok(TweenEase::curve(TweenCurve::create(
                        &keys,
                        mode(*interpolation)?,
                    )?))
                }
            },
        }
    }
}

pub(crate) fn mode(value: u8) -> Result<TweenCurveInterpolation, TweenError> {
    match value {
        0 => Ok(TweenCurveInterpolation::Linear),
        1 => Ok(TweenCurveInterpolation::CubicHermite),
        _ => Err(TweenError::InvalidValue),
    }
}

pub(crate) fn encode(ease: &TweenEase) -> serde_json::Value {
    use crate::tween_ease::{Direction, EaseDefinition};
    use serde_json::json;
    match &ease.0 {
        EaseDefinition::BuiltIn(ease) => json!({"kind":"built_in","ease":*ease as u8}),
        EaseDefinition::Back(direction, overshoot) => json!({
            "kind":match direction { Direction::In=>"in_back", Direction::Out=>"out_back", Direction::InOut=>"in_out_back" },
            "overshoot":overshoot,
        }),
        EaseDefinition::Elastic(direction, amplitude, period) => json!({
            "kind":match direction { Direction::In=>"in_elastic", Direction::Out=>"out_elastic", Direction::InOut=>"in_out_elastic" },
            "amplitude":amplitude,"period":period,
        }),
        EaseDefinition::Curve(curve) => json!({
            "kind":"curve","interpolation":curve.interpolation() as u8,
            "keys":curve.keys().iter().map(|k| [k.time,k.value,k.in_tangent,k.out_tangent]).collect::<Vec<_>>(),
        }),
    }
}
