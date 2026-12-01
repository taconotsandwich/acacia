use acacia_animation3d::clip::LoopMode;
use acacia_curve::CurveInterpolation;

#[derive(Debug, serde::Deserialize)]
struct Modes {
    #[serde(deserialize_with = "super::loop_mode")]
    looping: LoopMode,
    #[serde(deserialize_with = "super::interpolation_mode")]
    interpolation: CurveInterpolation,
}

#[test]
fn loop_mode_and_interpolation_mode_keep_their_declared_variant_tables() {
    let modes: Modes = toml::from_str("looping = \"ping_pong\"\ninterpolation = \"CubicSpline\"").unwrap();
    assert_eq!(modes.looping, LoopMode::PingPong);
    assert_eq!(modes.interpolation, CurveInterpolation::CubicSpline);

    let modes: Modes = toml::from_str("looping = 1\ninterpolation = \"cubic_spline\"").unwrap();
    assert_eq!(modes.looping, LoopMode::Loop);
    assert_eq!(modes.interpolation, CurveInterpolation::CubicSpline);

    let error = toml::from_str::<Modes>("looping = 3\ninterpolation = \"Step\"")
        .unwrap_err()
        .to_string();
    assert!(error.contains("3 is not a declared LoopMode value"), "{error}");
}
