use acacia_app::LaunchValueError;

use super::*;

const SECRET: &str = "s3cret-value";

fn launch_error(table: &str) -> LaunchTableError {
    match ProjectManifest::from_toml(&with_engine_packages(table)) {
        Err(ManifestError::InvalidLaunchTable(error)) => error,
        other => panic!("{table:?} gave {other:?}"),
    }
}

#[test]
fn launch_values_parse_by_key_and_default_to_none() {
    assert!(parse_test_manifest("").launch.is_empty());

    let manifest = parse_test_manifest(
        r#"
[launch]
"test.mode" = ""
"net.quic.trust" = " pin = a "
"net.listen" = "quic://0.0.0.0:7777"
"#,
    );
    assert_eq!(
        manifest.launch.into_iter().collect::<Vec<_>>(),
        [
            ("net.listen", "quic://0.0.0.0:7777"),
            ("net.quic.trust", " pin = a "),
            ("test.mode", ""),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );
}

#[test]
fn a_launch_key_follows_the_rule_of_every_launch_key() {
    for key in ["", "port", "Net.Listen", "net.listen_addr", "net..listen", "instance."] {
        let error = launch_error(&format!("[launch]\n\"net.listen\" = \"a\"\n{key:?} = {SECRET:?}\n"));
        assert_eq!(
            error,
            LaunchTableError::InvalidKey(LaunchValueError::InvalidKey { key: key.to_owned() })
        );
    }
}

#[test]
fn a_wrong_launch_key_is_named_with_the_form_of_a_key() {
    let error =
        ProjectManifest::from_toml(&with_engine_packages(&format!("[launch]\nport = {SECRET:?}\n"))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid [launch] table: launch key \"port\" is not valid: a key is two or more segments joined by `.`, \
         each one or more ASCII lowercase letters or digits, such as `net.listen`"
    );
}

#[test]
fn an_unquoted_launch_key_is_refused_with_its_quoted_form() {
    for (table, key) in [
        (format!("[launch]\nnet.listen = {SECRET:?}\n"), "net.listen"),
        (format!("[launch]\nnet.quic.trust = {SECRET:?}\n"), "net.quic.trust"),
        (format!("[launch.net]\nlisten = {SECRET:?}\n"), "net.listen"),
        (format!("[launch]\nnet.\"quic.trust\" = {SECRET:?}\n"), "net.quic.trust"),
        ("[launch]\nnet.port = 1\n".to_owned(), "net.port"),
        ("[launch.net]\n".to_owned(), "net"),
    ] {
        let error = launch_error(&table);
        assert_eq!(error, LaunchTableError::UnquotedKey { key: key.to_owned() }, "{table}");
        assert_eq!(
            error.to_string(),
            format!(
                "launch key `{key}` is written without quotes, which makes nested tables of its segments: write \
                 \"{key}\" = \"<value>\""
            )
        );
    }
}

#[test]
fn a_launch_value_is_text() {
    for value in ["1", "1.5", "true", "[\"a\"]", "2026-01-01"] {
        let error = launch_error(&format!("[launch]\n\"net.port\" = {value}\n"));
        assert_eq!(
            error,
            LaunchTableError::ValueNotText {
                key: "net.port".to_owned()
            },
            "{value}"
        );
        assert_eq!(
            error.to_string(),
            "the value of launch key `net.port` is not text: write \"net.port\" = \"<value>\""
        );
    }
}

fn assert_reserved(key: &str, reason: &str) {
    let error = launch_error(&format!("[launch]\n{key:?} = {SECRET:?}\n"));
    assert!(
        matches!(&error, LaunchTableError::ReservedKey { key: named, .. } if named == key),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!("launch key `{key}` cannot be set in the project manifest: {reason}")
    );
}

#[test]
fn the_data_directory_is_no_launch_value_of_a_project() {
    assert_reserved(
        "data.dir",
        "it is read to find the file the values of [launch] are packed in",
    );
}

#[test]
fn the_startup_world_is_no_launch_value_of_a_project() {
    assert_reserved("world.startup", "[build].startup_world says it");
}

#[test]
fn the_inspection_token_is_no_launch_value_of_a_project() {
    assert_reserved(
        "inspect.token",
        "a secret does not belong in a file that is packed into every build",
    );
}

#[test]
fn an_instance_key_is_no_launch_value_of_a_project() {
    for key in ["instance.name", "instance.view", "instance.color.main"] {
        assert_reserved(
            key,
            "whoever starts several instances sets the keys that start with `instance.`",
        );
    }
}

#[test]
fn a_launch_key_near_a_reserved_one_is_accepted() {
    for key in [
        "data.dirs",
        "game.data.dir",
        "world.startup.delay",
        "inspect.listen",
        "inspect.token.length",
        "instances.max",
        "game.instance.name",
    ] {
        let manifest = parse_test_manifest(&format!("[launch]\n{key:?} = \"a\"\n"));
        assert_eq!(manifest.launch.get(key).map(String::as_str), Some("a"));
    }
}

#[test]
fn a_launch_entry_that_is_no_table_is_refused() {
    let error = ProjectManifest::from_toml(&format!("launch = 1\n{}", with_engine_packages(""))).unwrap_err();
    assert!(matches!(error, ManifestError::Parse(_)), "{error:?}");
}
