use super::*;

#[cfg(feature = "acacia-animation2d")]
#[derive(Debug, serde::Deserialize)]
struct Direction {
    #[serde(deserialize_with = "playback_direction")]
    value: PlaybackDirection,
}

#[cfg(feature = "acacia-animation3d")]
#[derive(Debug, serde::Deserialize)]
struct Modes {
    #[serde(deserialize_with = "loop_mode")]
    looping: LoopMode,
    #[serde(deserialize_with = "interpolation_mode")]
    interpolation: InterpolationMode,
}

#[cfg(feature = "acacia-animation2d")]
fn direction(value: &str) -> Result<PlaybackDirection, toml::de::Error> {
    toml::from_str::<Direction>(&format!("value = {value}")).map(|parsed| parsed.value)
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn enum_accepts_declared_name_snake_case_and_declared_value() {
    for written in ["\"PingPong\"", "\"ping_pong\"", "1"] {
        assert_eq!(
            direction(written).unwrap(),
            PlaybackDirection::PingPong,
            "{written}"
        );
    }
    assert_eq!(
        direction("\"PingPongReverse\"").unwrap(),
        PlaybackDirection::PingPongReverse
    );
    assert_eq!(direction("0").unwrap(), PlaybackDirection::Forward);
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn enum_rejects_anything_else() {
    for (written, message) in [
        (
            "\"pingpong\"",
            "'pingpong' is not a PlaybackDirection variant",
        ),
        (
            "\"PINGPONG\"",
            "'PINGPONG' is not a PlaybackDirection variant",
        ),
        ("\"1\"", "'1' is not a PlaybackDirection variant"),
        ("4", "4 is not a declared PlaybackDirection value"),
        ("-1", "-1 is not a declared PlaybackDirection value"),
        ("1.0", "PlaybackDirection variant name"),
        ("true", "PlaybackDirection variant name"),
    ] {
        let error = direction(written).expect_err(written).to_string();
        assert!(error.contains(message), "{written}: {error}");
    }
}

#[cfg(feature = "acacia-animation3d")]
#[test]
fn animation3d_enums_follow_the_same_rule() {
    let modes: Modes =
        toml::from_str("looping = \"ping_pong\"\ninterpolation = \"CubicSpline\"").unwrap();
    assert_eq!(modes.looping, LoopMode::PingPong);
    assert_eq!(modes.interpolation, InterpolationMode::CubicSpline);

    let modes: Modes = toml::from_str("looping = 1\ninterpolation = \"cubic_spline\"").unwrap();
    assert_eq!(modes.looping, LoopMode::Loop);
    assert_eq!(modes.interpolation, InterpolationMode::CubicSpline);

    let error = toml::from_str::<Modes>("looping = 3\ninterpolation = \"Step\"")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("3 is not a declared LoopMode value"),
        "{error}"
    );
}
