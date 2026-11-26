use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize)]
enum Example {
    Forward = 0,
    PingPong = 1,
    PingPongReverse = 2,
}

#[derive(Debug, serde::Deserialize)]
struct Document {
    #[serde(deserialize_with = "example")]
    value: Example,
}

fn example<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Example, D::Error> {
    deserialize(
        deserializer,
        "Example",
        &[
            ("Forward", Example::Forward as i64, Example::Forward),
            ("PingPong", Example::PingPong as i64, Example::PingPong),
            (
                "PingPongReverse",
                Example::PingPongReverse as i64,
                Example::PingPongReverse,
            ),
        ],
    )
}

fn parse(value: &str) -> Result<Example, toml::de::Error> {
    toml::from_str::<Document>(&format!("value = {value}")).map(|parsed| parsed.value)
}

#[test]
fn accepts_declared_names_snake_case_and_declared_integers() {
    for written in ["\"PingPong\"", "\"ping_pong\"", "1"] {
        assert_eq!(parse(written).unwrap(), Example::PingPong, "{written}");
    }
    assert_eq!(
        parse("\"PingPongReverse\"").unwrap(),
        Example::PingPongReverse
    );
    assert_eq!(parse("0").unwrap(), Example::Forward);
}

#[test]
fn rejects_other_values_with_the_declared_type_name() {
    for (written, message) in [
        ("\"pingpong\"", "'pingpong' is not a Example variant"),
        ("\"PINGPONG\"", "'PINGPONG' is not a Example variant"),
        ("\"1\"", "'1' is not a Example variant"),
        ("4", "4 is not a declared Example value"),
        ("-1", "-1 is not a declared Example value"),
        ("1.0", "Example variant name"),
        ("true", "Example variant name"),
    ] {
        let error = parse(written).expect_err(written).to_string();
        assert!(error.contains(message), "{written}: {error}");
    }
}
